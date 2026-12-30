<p align="center">
  <img src="assets/sikkatu.png" alt="SIKKATU: an ancient Sumerian cuneiform artifact" width="720">
</p>

<h1 align="center">SIKKATU</h1>

<p align="center">
  <b>Autonomous house designer</b><br>
  From a few words and a sketch to a complete, checked house design:<br>
  architecture, structure, rebar and building services.
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <img alt="License: AGPL-3.0-or-later" src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-orange">
  <img alt="Status" src="https://img.shields.io/badge/status-specification%20done%20%C2%B7%20coding%20in%20progress-yellow">
</p>

---

## Our goal

Every person should be able to get a safe, well-engineered home, and the cost of design should not stand in the way.

**Our main goal is to give every person on Earth a free, high-quality design of their future home.** Today that design is paid work: architects, structural engineers and the other designers around the construction business spend weeks or months on it, and it costs thousands of dollars. It also carries a big and frequent risk: you run into unqualified people with diplomas who produce faulty designs, and then the house cracks or even collapses. SIKKATU is built to do that work itself, so that a private house no longer needs a paid design team: the time drops by orders of magnitude and the cost to almost nothing. What stays with a human is what the law requires in many countries: the permit to build and the signature under the design.

> **Status.** The detailed technical specification is complete and kept private. Implementation is in progress and there is no release yet; the newest build can be tried on an Android tablet, as [a plugin for Operit](docs/operit.md). Watch or star the repository to follow along. Development progress is reported on the [project status page](docs/PROJECT_STATUS.md).

## Free for everyone, no hidden agenda

SIKKATU is free and will stay free. The open code here is not bait for a paid service: there is no paid service.

- **No paid tier.** No "pro" version, no subscription, no credits, no account, now or later. Every feature is for everyone.
- **No bait and switch.** A common trick among "free, open-source" building tools: the promo videos show an AI that designs the building for you, while the fact that this generator is not in the repository, runs only on the vendor's servers and is paid for with credits and subscriptions is mentioned in passing, deep in the README, where an ordinary person will not find it. Their open code is a shop window and a client for their paid cloud. SIKKATU is the opposite: everything that designs the house (floor plans, structure, analysis, reinforcement, building services, checks, drawings) is in this repository under AGPL-3.0-or-later and runs on your own device.
- **No SIKKATU cloud.** We run no servers, so nothing about you or your house comes to us, and there will be nothing to sell you later.
- **The language model is your choice:** your own key with a provider you pick, or a model you run yourself. SIKKATU adds nothing to what the provider charges.
- **The only money involved is voluntary:** donations (see below) speed up development and buy nothing.

## What it does

You draw the plan of the house you like, roughly, on paper or in any CAD program, and describe the rest in plain words (a borehole log and an outline of your plot help too). SIKKATU does the rest:

1. **Reads the brief** and asks only for what is missing.
2. **Takes your plan as the floor plan** within about 20 cm: walls snap to a 100 mm grid and to the column lines, and you see every change it made. No plan yet? It generates floor-plan variants and applies the one you choose.
3. **Derives the structure:** frame, driven RC piles, foundation, loads.
4. **Analyses it** with a finite-element solver: statics, vibration modes, wind, seismic.
5. **Selects and details the reinforcement.**
6. **Designs the building services:** air conditioning and hot water, ventilation, water supply and drainage.
7. **Verifies everything independently,** then **exports** IFC4, DXF drawings, schedules, quantities, a cost estimate and a calculation report.
8. Opens the result in SikkatuCAD for viewing and small edits, and re-designs after your edits.

## What sets it apart

This is the design as specified; implementation is under way.

- **Written in Rust.** One Cargo workspace, memory-safe, fast, no Python in the production path. Built for Android: it runs in a Linux (aarch64) environment on an Android tablet.
- **Designed to the Russian building norms (SP / GOST).** We consider them among the most demanding in the world: they were written for harsh climates, heavy snow, frost and seismic regions, and they produce solid, durable houses. Houses of other building cultures, such as British and tropical-country construction, are in most cases light, flimsy structures that do not protect from the climate and do not save energy. Norms are pluggable packages, so other norm sets can be added later.
- **Engineering systems are part of the design,** not an afterthought: VRF air conditioning with a hydro module for hot water, supply and exhaust ventilation with the wall openings and their coordinates for a precast-concrete wall factory, copper water supply with soldered joints, and drainage. Sheets follow GOST 21.601 and 21.602.
- **Cooling by the climate of your plot,** not by the square metre. SIKKATU takes the weather station nearest to your plot, out of some 17,000 in the world, and follows the heat through your house hour by hour: the sun on every side, the shade of the eaves and of the storey above, what the walls keep until the evening, people and the kitchen, the air from outside and the damp in it. Every room gets the cooling of its own worst hour, and you hear what brings the heat in and what better glass, a light roof or more insulation would save. What you have not said is taken as usual and named, and until you say it the numbers are called an estimate.
- **Air conditioners chosen for your house, each with its place.** By the confirmed tables of the maker SIKKATU takes the smallest indoor unit that is enough for a room at its own worst hour, for the heat and for the damp, and the smallest outdoor unit that is enough for the whole house with its pipes as long as they will be. Then it finds where every machine goes: over the ceiling or on a wall, clear of beams and doors, with the ceiling no lower than a home should have it; outside by a wall, away from the windows, so that the night is quiet. It reckons the nights as well: a unit too strong for the bedrooms alone would run and stop by turns until the morning, and you hear that before you buy it. You get up to three ways to choose from, with the units out of sight or on the walls, one system or one for every storey, and you hear what speaks against each. Look at them on the plan and take the one you like.
- **Equipment data comes from manufacturer documents,** not from a model's memory or hard-coded tables. SIKKATU finds the maker's manual on the internet or takes yours (for example Midea VRF), reads its tables and the charts drawn in straight lines, and keeps each value with its page and table. No number passes through the language model: it says only what a row or a column is. What two ways of reading see differently waits for you beside the page of the document, marked there, and only you can confirm the data. The slips of makers come to light that way too: in one manual the same unit has 28 kW in one table and 28.5 kW in another. The units are selected and the pipework is designed from these data.
- **The language model proposes, Rust decides.** The model turns words into structured input and explanations. Geometry, calculations, norm checks and every number in the output are computed and verified by deterministic code. A number without a source is rejected.
- **Independent verification.** A separate crate re-checks the design from the model alone, with more than a hundred machine-readable issue codes. It goes round the frame as one would on the site: nothing hangs in the air, everything lies far enough on what bears it, and no two parts stand in one place. Houses broken on purpose, by sixty-six mistakes a person might make and by thousands of small damages, show whether each check sees what it is there for.
- **Every house calculated twice.** SIKKATU's own solver needs no other program. Where [suanPan](https://github.com/TLCFEM/suanPan), an independent open-source finite-element program, is at hand, it calculates the same house again, and SIKKATU says whether the two agree.
- **It knows how the house sways.** Push a house and it goes to and fro in its own time; what an earthquake or a gust does to it depends on that. SIKKATU finds the slowest of these ways to sway, says how much of the house each of them moves, and counts them a second time by another method, so that none is lost in silence. Half of every wall sways with the floor over it, as in a real house. It tells you when a push would turn the house before it sways, which is hardest on the columns at the corners. And it does not hide that a real house, held by its walls as well, sways several times faster than its frame.
- **Every house is held against itself.** What lies on it is weighed twice, by separate code; the piles must give back what lies on the house, and in the same place; what every column brings down is held against a count by hand; the largest forces are read where the norms choose reinforcement. CI takes twenty-six houses from the words of the client to the forces in their piles, twice on each of two kinds of processor, and the files match to the last byte.
- **Your plot as it is, and the house where it will stand.** Outline the plot in Google Earth and give SIKKATU the file, or read it the table of corners off your papers: it checks the area, finds a digit that was misread, lays the house along the plot and gives it back for Google Earth, on its own ground. A water tank, a hot tub, a grand piano or a brick stove you mention is weighed, and its load goes down to the piles; if you mention none, SIKKATU asks.
- **A refusal with a way out.** When a house does not come out on a plot, SIKKATU builds it again with one thing changed, the area, the storeys, a setback or a room, and names only the changes that gave a house. On a narrow plot it tries a long narrow house before it refuses. For a house in Russia it counts the hours of sun in the rooms, as the sanitary rules ask, and shows the variants with sun first.
- **A roof the way you want it.** SIKKATU asks which roof you would like and builds it together with the plan: a gable or a hip, with the slope you name, or steep in the middle and gentler toward the edges; short eaves that leave the sky to your windows, or long ones against the sun and the rain; no higher than you say. The ridge runs along the house, the walls rise to the slopes, and the eaves give way to the boundary of the plot, to the setback and to the windows under them. You are told how high the house is, how much there is to cover, what may be laid on such a slope and how much of the sky the roof leaves you. Change your mind later, and the new roof goes over the same rooms. The weight on every rafter, those along the hips too, goes down to the piles. Snow is reckoned as it lies: evenly, then on each side of the ridge the wind may carry it to, and deeper in a valley.
- **The frame of that roof, down to its joints.** Say timber or steel, or let SIKKATU take what is usual where you build; where timber is too weak for the roof it takes steel and tells you. It chooses the rafters, those along the hips, the purlins and the posts, and the straps that keep a gable from leaning over, for the weight of the covering, for every way the snow may lie, for the wind that presses and the wind that lifts, and for a man at work on the roof. It works out what holds the ridge, the eaves, the corners of a hip, the line where a slope turns gentler and the battens in the wind: how many nails, screws, bolts, angles and studs, or how long a weld. Where the roofs of two wings meet, a leg of its own lies under the valley and bears the short rafters of both slopes, and the post under its top may stand on a beam of the roof itself, so that the house needs no column more for it. You get a set of drawings to build by: the whole frame, what has to stand in the concrete before it is poured, the plan of the rafters, the sections, every joint to scale with each nail and bolt in its place, how to cut each member, and what to buy. What the rafters push and what the wind lifts goes into the bars of the beams and columns under them, and every stud of the roof stands in the concrete between those bars. In the IFC model the rafters are cut as they are sawn, and the covering lies on them. Separate code reckons the same roof another way, and looks at every joint as solid bodies: whether each bolt holds, and whether anything stands in the way of anything else.
- **Terraces on the roofs of the wings.** Ask for a house shaped like a U, and its two wings get flat roofs that you walk out on from the bedrooms and the bathrooms upstairs, round a yard of your own. SIKKATU builds them layer by layer: the slab lies lower, so that there is no high step at the door; over it insulation where there are winters, a screed that falls to the drains, waterproofing carried up the walls, and the paving you choose, from tiles on supports to boards. A parapet 1.2 m high goes round it. The rain leaves inside the house where a pipe outside would freeze and through the parapet where it would not, and by an overflow when leaves have stopped the drains; the slab is strong enough for the water that stands there until then, for the snow that drifts to the wall and for the people on it. You get a plan of every terrace with its heights, falls and drains, and its joints to scale with every layer.
- **Walls layer by layer, as you say them.** Blocks, brick or precast panels of reinforced concrete; stone wool of a maker you name, or any other insulation; a facing of brick, stone, plaster, boards, siding or solar panels. How thick each layer is is your choice, and SIKKATU tells you which sizes there are. Say what you know: what you leave out it takes itself and tells you, and it asks when a thickness looks like a slip. The insulation goes round the columns without a cold bridge, the bricks have air behind them, and they stand on the foundation, not on the floors: its beams are wider under them, with bars of their own there that hang on the columns, so that the bricks do not twist them. Boards and solar panels hang on a metal frame instead, whose brackets reach through the insulation to the wall: SIKKATU leaves them the air they need, tells you how long to order the brackets for the wall and for the columns, reckons their weight on the beams and the heat that goes out by the brackets, and tells you how much wall there is on each side of the world. The rooms, the windows, the roof, the weight and the piles follow the wall, the heaviest panel is named for the crane, and the model shows every layer. A panel cannot hold the landing of a stair, so two posts with bars of their own hold it instead. The beams over the walls of every storey close into a ring, so a separate ring beam is not needed.
- **Reinforcement that is easy to tie and hard to spoil.** The bars of all columns, beams, slabs, stairs and pile caps are chosen at once, by exact strength under every combination of loads: no more than three diameters in a frame, columns that cannot be turned the wrong way, bars that pass each other in every joint, in every floor two nets of one kind of bar with one bar more between every two where that is not enough, and on the heads of the piles under a column a basket that is tied on the ground and set down as it is. Then SIKKATU makes the mistakes of a building site for you: it forgets a bar, treads down the top ones, leaves out every second stirrup or every second bar of a slab, waters the concrete, drives a pile beside its place. The house has to carry all its loads after any one of them, and where a part cannot, SIKKATU names it. It tells the piling crew how far from its place any pile may stand before anything has to be changed. Separate code reckons every part again, and the strengths are held against another program and a published manual. Then every bar gets its place, its length and its bends: whole bars wherever the shops have one long enough, none through another one, and a list of what to buy and how to cut it that leaves 3 to 8 % over. Separate code builds all the cages again from that list alone and looks for what is wrong with them. All of them are in the IFC model of the house too, each in its place and bent as it will be bent, with its number and its mark: any program that opens IFC shows which bar goes where, on a phone at the site as well. Where a part has no room for its bars SIKKATU makes it larger and reckons the whole house anew until everything holds, and of the houses that hold it takes the cheapest. A size or a concrete you have decided yourself stays as you said it; where it is too small, SIKKATU says so and says how much is enough. The drawings of the bars come next.
- **A bill you can order by.** SIKKATU counts everything the house takes. Every cubic metre of concrete is counted once, where a column, a beam and a slab share a corner too, and then once more in another way: the two have to agree before a file goes out. You get the house the way it is built, pour by pour: how much concrete to order for each, how much shuttering to put up, which bars to tie before it. Then how many bars of what length to buy, how to cut each of them with little left over, how to bend each shape, and the chairs under the upper nets out of the offcuts; the piles, the walls, the doors and windows, the roof along its slope, the terraces layer by layer, the floors measured three ways. It is one workbook for people, plain tables for programs, a file for the machine that bends the bars, and the same numbers on every element of the IFC model. What hangs on your ground and your blocks it asks you instead of inventing it.
- **Drawings a builder can work from.** As soon as the plan is yours, SIKKATU draws it: a plan of every storey, the roof, four sides, two sections with what the floors are made of, every kind of window and door to order, the house on its plot and the axes it is marked out by, with the points in a file for a total station. Sizes, marks and names find their places by themselves, off each other and off the lines, so nobody has to tidy a sheet up. A window keeps its number when you change another one. The sheets are ordinary DXF drawings at true size with a standard title block, in your language, and before you get them a separate reader goes through every one: each size says what it measures, each room and each window is told about.
- **The house beside the conversation.** One file puts SIKKATU into [Operit](https://github.com/AAswordman/Operit) on an Android tablet ([how](docs/operit.md)): you talk, and the plan, the variants, the piles and every change stand beside your words and follow them. Touch a room and say what to change in it; each change tells who made it and why, and can be taken back. All of it runs on the tablet: only the conversation with the model you chose goes outside.
- **The house from all sides, and your hands on it.** On the same screen the house turns under a finger: from outside, a storey without its roof, a variant before you take it, the way of its weight down to the piles, how much of its strength is taken. One button opens it in [SikkatuCAD](https://github.com/sikkatu/SikkatuCAD), our viewer and editor for the same tablet. The sketch you draw there, the notes you write on a wall and the wall you move come back by themselves, are checked like any other change, and your note gets its answer.
- **Fully reproducible.** Every change goes through one dispatcher and is written to a hash-chained journal. Any release can be rebuilt from the model with one command, and the files match bit for bit.
- **Built for agents and for people.** The same operations are available through a CLI, an HTTP API, MCP and a plugin for Operit, and the project directory is plain JSON that a human or another agent can read.
- **Open source under AGPL-3.0-or-later.** The code stays open; houses designed with it can be freely used and sold.

## Safety and responsibility

SIKKATU produces a design package. It does **not** sign or certify anything, and it does not replace the permits and the signatures the law of your country asks for. The analysis does not cover wind and earthquakes yet, and there are no drawings of the reinforcement: until both are done, do not build from the package. The software is provided without warranty (see the license).

## Roadmap

| Phase | Content |
| --- | --- |
| 0 | Platform and risky-spot spikes (no product code) |
| 1 | Project model, schema, hash-chained journal |
| 2 | IFC export and read-back, verification core, dispatcher, CLI |
| 3 | Words and sketch to architecture |
| 4 | Frame, loads, first structural analysis |
| 5 | Reinforcement and piles, schedules, quantities |
| 6 | Dynamics, wind and seismic, drawings, report, interfaces |
| 7 | Editing finished projects, version diff, cost, acceptance of v1 |
| 8 | Engineering systems: VRF, hot water, ventilation openings, water supply, drainage |
| 9+ | Photo input, soil springs, IFC import, electrical, other norm sets |

## Support the project

SIKKATU is coded on a self-hosted AI server, which is not very fast. Donations let us pay cloud AI providers and speed up development. The project will keep moving without donations, only more slowly.

**Bitcoin (BTC):** `bc1ptchy3yh0jku4k89a4vvnxz23hefha9zlf58axfvse7hxy4zqceksmqurw9`

Donations are voluntary and do not buy influence over the roadmap or any promise of delivery dates.

## License

[GNU Affero General Public License v3.0 or later](LICENSE) (`AGPL-3.0-or-later`). If you modify SIKKATU and distribute it or offer it as a network service, you must publish your changes under the same license. The designs it produces are yours.
