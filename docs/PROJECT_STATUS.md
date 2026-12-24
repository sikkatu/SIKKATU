# SIKKATU — Project Status

Overall estimated progress: 49.4%
Current stage: Phase 4
Development status: Active development

## Overall Progress

SIKKATU is an open-source engineering software project under active development.

The initial repository infrastructure has been established, and the first technical prototypes have been implemented and tested.

Estimated overall project completion: 49.4%.

This is an indicative estimate of implementation progress against the planned project scope.

## Development Progress

| Phase | Name | Progress |
| --- | --- | --- |
| 0 | Platform Validation and Technical Prototypes | 100% |
| 1 | Model and Journal | 100% |
| 2 | Core Application Foundation | 100% |
| 3 | Architectural Design | 100% |
| 4 | Structural Analysis | 88% |
| 5 | Reinforcement and Quantities | 0% |
| 6 | Engineering Analysis and Documentation | 9% |
| 7 | Editing, Evaluation and v1 Acceptance | 0% |
| 8 | Building Engineering Systems | 0% |

Phase percentages represent estimated completion within each phase. The overall percentage is calculated separately across the complete project scope.

## Phase 0 — Platform Validation and Technical Prototypes

Estimated completion: 100%

Phase 0 contains six independent technical validation work items.

| PR | Work item | Status |
| --- | --- | --- |
| 0.1 | Platform validation | Completed |
| 0.2 | Geometry prototype | Completed |
| 0.3 | Drawing interoperability | Completed |
| 0.4 | IFC interoperability | Completed |
| 0.5 | Structural calculation validation | Completed |
| 0.6 | Application integration validation | Completed |

### Verified Results

- Target ARM64 environment successfully validated.
- Initial build toolchain and system compatibility checks completed.
- Geometry prototype tested against 29 reference cases.
- Geometry results compared across x86_64 and ARM64.
- Cross-platform test outputs matched byte-for-byte.
- Initial DXF writing and read-back implemented.
- Basic drawing entities, text and layers tested.
- The full test sheet (hatches, a dimension, a block, a table, a paper layout at 1:50, a line type, the link to the model) is written, read back and read by the SikkatuCAD core in CI; checked on the tablet screen as well.
- IFC writing and reading validated on a two-storey house model with 5,227 reinforcing bars.
- IFC files matched byte-for-byte between x86_64 and ARM64 and opened in SikkatuCAD on the tablet.
- Structural solver validated on the tablet: reference beams, frames, springs, pile caps and modal analysis match hand calculations; all acceptance checks pass on ARM64.
- Solver results are byte-for-byte repeatable; the ARM64 solver build is published once and pinned by checksum.
- Operit integration verified on the tablet: the assistant reaches the designer over local HTTP (the main route), MCP and the terminal, with Cyrillic intact, long operations as jobs, file locks in the Linux environment and files delivered to SikkatuCAD.

Phase 0 is complete.

## Phase 1 — Model and Journal

Estimated completion: 100%

Phase 1 contains four work items: the repository foundation, the geometry kernel, the project model and the journal.

| PR | Work item | Status |
| --- | --- | --- |
| 1.1 | Repository and CI | Completed |
| 1.2 | Geometry kernel | Completed |
| 1.3 | Project model | Completed |
| 1.4 | Journal, transactions and locking | Completed |

### Verified Results

- Workspace of sixteen crates with CI checks for formatting, lints, tests, licences, the project schema and reference sets.
- Geometry kernel on integer millimetres: areas, orientation, point location, self-intersection, inset, buildable area and boolean operations.
- The kernel passes 33 hand-checked cases and property tests; its results file matches byte-for-byte on x86_64 and on ARM64 (the tablet).
- Project model: the types of the project file and its JSON Schema, a canonical form with content hashes, findings with Russian messages, the model checks and the change record of each operation.
- Three sample projects (empty, a two-storey house on pile caps, an L-shaped house on a raft) load and save byte-for-byte and pass the model checks; each kind of model defect has a broken sample that gives exactly its own finding. The owner approved the sample house plans.
- Journal of operations: every call is one line chained by hashes; changes go through a transaction with rollback, crash recovery and snapshots; the project lock lets reads run in parallel and keeps writes apart. Tests in CI cut a write short in the middle and run two processes on one project; they pass on x86_64 and on ARM64 (the tablet).

Phase 1 is complete.

## Phase 2 — Core Application Foundation

Estimated completion: 100%

Phase 2 contains six work items: the SikkatuCAD core as a library, the operation registry, the command line, the verification core, IFC export and the check of exported models by the SikkatuCAD core.

| PR | Work item | Status |
| --- | --- | --- |
| 2.1 | SikkatuCAD core as a library without JNI | Completed |
| 2.2 | Operation registry, dispatch and effect gates | Completed |
| 2.3 | Command line | Completed |
| 2.4 | Verification core | Completed |
| 2.5 | IFC export | Completed |
| 2.6 | Check of exported models by the SikkatuCAD core | Completed |

### Verified Results

- The SikkatuCAD core (release 1.3.3; release 1.3.5 since PR 3.9) links into Sikkatu as a library without JNI behind an optional build feature; it builds and answers inside the process on x86_64 and on ARM64 (in CI and on the tablet).
- Every call goes through one entrance with the operation registry, the effect gates and the journal: the operations of phase 2 (catalog, project, journal, model and release reading) work on x86_64 in CI and on ARM64 on the tablet, including dry runs that write nothing.
- The `sikkatu` command line works on top of that entrance: short commands built from the operation registry, Russian output in a terminal and JSON otherwise, a confirmation phrase in the terminal for irreversible operations; checked on x86_64 in CI and on ARM64 on the tablet.
- The verification core runs every check through one suite with `schema` as its gate: `sikkatu verify` (`verify.all`) answers with the checks that ran and those that did not, the findings and what was not verified; a rule pack of norms loads only when every rule names its source; checked on x86_64 in CI and on ARM64 on the tablet.
- `sikkatu export` writes the model as IFC4 into `out/model.ifc` with its `manifest.json`: walls with doors and windows, rooms, slabs, the roof, the stair, columns, beams, pile caps, grade beams and piles, each with a GlobalId that stays the same through every rebuild and its Sikkatu id; the file is read back and checked against the model before it replaces `out/`, a model with errors is not released, and a crash in the middle never leaves a half-written `out/`; checked on x86_64 in CI and on ARM64 on the tablet, and the file opens in SikkatuCAD.
- The release is checked a second way, by the SikkatuCAD core: `sikkatu export` and `sikkatu verify` ask it to build every element of the IFC file, through its `cadtool` or inside the process, and a release with an element the core cannot build is not made; without the core the release is made and the answer says the file was not checked by it. Wall bodies now end at the faces of the columns and under the beams. Checked on x86_64 in CI and on ARM64 on the tablet, where the `cadtool` of SikkatuCAD checks the release of a sample house.

Phase 2 is complete.

## Phase 3 — Architectural Design

Estimated completion: 100%

Phase 3 contains eighteen work items: the language model client, the brief and the site, the sketch and the boreholes, the core of the plan generator, its openings, stairs, roof and editing, the agent with its dialogue and safeguards, the plan taken from the user's own sketch, and the site investigation report read from the user's PDF, first as a spike; and seven that fix what a review of the repository found in them: the integrity of a project, the language model with privacy and the agent, the brief, the sketch, the editing and checks of a plan, the plan generator, and the norms, IFC and repository with the closing of the phase; the languages of the user; and the user's answer to the variants given in SikkatuCAD.

| PR | Work item | Status |
| --- | --- | --- |
| 3.1 | Language model client | Completed |
| 3.2 | Brief and site | Completed |
| 3.3 | Sketch and boreholes | Completed |
| 3.4 | Plan generator: core | Completed |
| 3.5 | Plan generator: openings, stairs, roof and editing | Completed |
| 3.6 | Agent: dialogue and safeguards | Completed |
| 3.7 | Plan from the user's sketch | Completed |
| 3.8 | Reading site investigation reports in PDF: spike | Completed |
| 3.9 | Site investigation report from PDF | Completed |
| 3.10 | Integrity of a project | Completed |
| 3.11 | Language model, privacy and the agent | Completed |
| 3.12 | Brief: the user's words and the architect's knowledge | Completed |
| 3.13 | Sketch | Completed |
| 3.14 | Plan editing and plan checks | Completed |
| 3.15 | Plan generator | Completed |
| 3.16 | Norms, IFC and repository; closing the phase | Completed |
| 3.17 | Languages of the user | Completed |
| 3.18 | The answer to the variants from SikkatuCAD | Completed |

### Verified Results

- The language model client answers in three modes: live from a profile (a Messages API or an OpenAI-compatible server, also one on the user's own machine), from a file of recorded answers, or not at all; every live answer is recorded and the same request is answered again from the record. An answer is taken only when it matches its full JSON schema and its quotes are in the user's words, with one repair, otherwise nothing of it is applied; the API key never leaves its header, and plain HTTP goes only to the user's own machine. Checked on x86_64 in CI and on ARM64 on the tablet, where the client reaches the API of the model over TLS.
- The brief takes the words of the user, in Russian or English, and keeps every value with the words it came from: storeys, the plot and its setbacks, the side of the entry, the area of the house, and the rooms with their areas, storeys, links and windows. The facts come from an outside agent, from the language model, or, without a model, from a plain reading of simple briefs that gives the same facts. A contradiction writes nothing; the brief names what it lacks with at most three questions, says when its rooms cannot fit on the plot, and gives a summary of at most 15 lines with its assumptions for the user to confirm. Ten sample briefs, read by the owner, are read from recorded answers to the same bytes every time. Checked on x86_64 in CI and on ARM64 on the tablet.
- The sketch and the boreholes: a DXF sketch on the layers `SKT_*` becomes the plot, the rooms with their names, kinds and areas, their neighbours, the side of the entry and the north, every value with its file and the handle of its object; a sketch in wrong units or with an open or self-crossing contour writes nothing, and its captions reach the language model only as data. `sikkatu sketch render` draws what was read back into a DXF file for the user to compare. A site investigation report transferred to `geology.json` (a real Thai report of four boreholes, made anonymous) is taken with its logs, pile tables, pressures and recommendations; the boreholes are placed by UTM, and a sample whose laboratory values contradict its blow count is flagged. Checked on x86_64 in CI and on ARM64 on the tablet, and the readback opens in SikkatuCAD.
- Reading site investigation reports in PDF (spike): `pdf_oxide`, pure Rust, turns every page into lines in which a row of a table stays whole, and into an image for a scan; the 166 rows of a real Thai report of four boreholes and the rows of test pages in English, Russian, Chinese and Thai come out whole, and the letters of Chinese and Thai come out right. Checked on x86_64 in CI and on ARM64 on the tablet.
- Plan generator, core: from a confirmed brief and the plot, up to five variants of the house with its storeys, rooms, walls on the axes of a grid and one place for the stair on every storey; the same seed gives the same bytes. Each variant passes the plan check: rooms neither overlap nor leave gaps, every storey has one outline, the house keeps its setbacks and the free share of the plot of the Thai building rules, rooms keep their areas, widths and storeys, beams stay within their span; a brief no plan can serve answers what stood in the way and what to relax. A thousand random briefs hold these rules. Checked on x86_64 in CI and on ARM64 on the tablet, with the same bytes.
- Plan generator, openings, stairs, roof and editing: every variant now has doors along a tree of the rooms from the entrance that runs only through the rooms one passes through, so that no room is entered through a bedroom or a bathroom, each door swinging into the room it serves; windows sized to the project that give every room that needs daylight at least an eighth of its floor in glass (more where the brief asks for more glass); a straight or U-shaped stair between the storeys; a flat or shed roof, with the walls under the slope raised to it; and columns only where the frame needs them. The thresholds of the norms, such as daylight and the steps of a stair, are rules of the norm package, each with its clause of the Russian building codes. The plan check also asks for daylight, a way into every room through the rooms one passes through, stairs of safe steps and openings clear of the frame. `plan.apply` puts the chosen variant into the model in one step, and the plan is marked stale when the brief changes after it; a wall can be moved, a room resized, two rooms swapped, and an edit that breaks the plan is rolled back. The IFC file carries the types of the doors and windows with their way of opening and size, and the sloping walls. Six sample briefs give the same plans byte for byte, and `plan-sheet` draws the variants on one DXF sheet for the owner to mark. Checked on x86_64 in CI and on ARM64 on the tablet, with the same bytes.
- Agent, dialogue and safeguards: `sikkatu chat` talks with the user about the house. While the brief is being made, the user's words go into it as they are; the agent asks at most three questions at a time, names the assumptions and shows the summary to be confirmed, then builds the variants of the plan, explains them in words, applies the one chosen and edits it on request. The program, not the model, gives every number, and a number without its source is marked as not verified. Every call of the agent goes through the same gates and journal as the command line: what cannot be undone is refused to it, and where the project asks for it a destructive change waits for the person's confirmation in the terminal. Text that is not the user's own, such as the captions of a sketch, reaches the model only as data; instructions hidden in it are flagged and the user is told. After every change the plan is checked, and the loop of fixes stops when it converges, repeats itself or reaches its limit, keeping the best state. `project.status` and `project.list` say where a project stands, and `ops.replay` repeats its journal from the start. A dialogue of ten replies gives the same transcript and journal from recorded answers every time. Checked on x86_64 in CI and on ARM64 on the tablet.
- Plan from the user's sketch: a sketch drawn in SikkatuCAD or any CAD program, with rooms, doors, windows and a stair on each storey, becomes the plan of the house as drawn. Walls go to the nearest lines of a 100 mm grid, sides drawn with a gap or an overlap become one wall, and no wall moves more than 200 mm from where it was drawn; every move is listed with its reason, and the rooms are compared in a table: drawn, on the axes and inside the walls. Where the sketch says nothing, the program adds what the house needs: a door into a room that cannot be entered, an entrance, windows where daylight is short, the roof. A sketch that cannot keep within the tolerance, or a stair too short for its storey, is refused with what stands in the way and the ways out. Three sample sketches give the same plans byte for byte, and `plan-sheet --sketch` draws the plan over its sketch. The agent now takes the sketch path first and names the areas of the rooms against the brief. Checked on x86_64 in CI and on ARM64 on the tablet.
- Site investigation report from PDF: the user's report, a PDF from a laboratory of any country, is read by the language model twice, the second time from the last page back and in other words, and a scanned page as a picture; every value carries its page and the words of the report, and a value whose words are not on its page is not taken. The program, not the model, converts the units (feet, pounds per cubic foot, tons per square metre, kilograms per square centimetre and others), reads blow counts and refusals, and checks the report against itself: the plasticity index, the blows, the limits of a sample, the thickness of a layer, the friction, capacity and allowable load of piles, the pressure under a footing by its formula, the number of boreholes, the object named in the introduction and in the engineer's statement, and every borehole a page names. What comes out is a draft of the transfer, now also with the layers or soil elements of the report, cone penetration tests and the parameters of piles by layer, and a list of what to ask the user, each item with its page; the agent asks, and advises asking the laboratory for a corrected report when the report is wrong. On the tables of a real Thai report the checks find exactly its one arithmetic mistake. Six short test reports (English, Russian, Chinese, Thai, a cone test and a scan) give the same drafts byte for byte from recorded answers. With it, the raft of a house on piles is written to IFC as the slab of the ground floor, room names in Spanish, Chinese and Thai are understood, and the SikkatuCAD core is that of release 1.3.5. Checked on x86_64 in CI and on ARM64 on the tablet.
- Integrity of a project: a phrase or a file can no longer leave a project that does not open. A change whose model would not read back is rolled back; a plot or a setback in millimetres or centimetres is read in metres; a statement beyond what one reply can state (storeys, the plot, setbacks, areas, the roof, the budget) is refused to an outside agent, repaired by the language model and left out, with its words, by the plain reading. A project whose `project.json` does not read still says what is wrong, shows its journal and is brought back from a snapshot, the broken file kept beside it; every change of the model takes a snapshot and failures push none out; a snapshot copied back by hand is no longer taken for a crash, and a hand edit is recorded as made outside Sikkatu. A directory that is no project is left as it was, a dry run or a broken model setting stops only what asks the model, a borehole kilometres away is refused as a mistake in its coordinates, and old plan runs can be removed. Checked on x86_64 in CI and on ARM64 on the tablet.
- Language model, privacy and the agent: Sikkatu works with the language models of today. A request carries a temperature or a token field only where the model takes it, the model has room to think before it answers, and an answer cut off at its limit or declined says so instead of looking like a broken answer. The schemas of the answers stay within what the API can force; a busy or briefly unreachable service is asked again after a growing pause or the wait it names; a wrong answer is not served again from the record, and the record mends itself after a crash. The project is not locked while the model thinks. Where the plot lies never goes to the model in the dialogue; applying a variant takes the run whose variants the user saw; a dialogue cut off in the middle says on reopening what was done; words that change a confirmed brief are read as the brief whatever the model does; and the SikkatuCAD tool runs within limits of time, memory and output, without the keys of the user. Sikkatu also works with a model on the user's own server: plain http to it inside a private network such as WireGuard, the sampling and the thinking the model asks for, the fields of each answer named in the request, a short answer read with the question it answers, and a "yes" to the summary that confirms it. On the owner's MiMo-V2.6-Pro the ten sample briefs are read with 97.7% of their facts, and a live dialogue went from the owner's own description of a house to a confirmed brief and an applied variant. Checked on x86_64 in CI and on ARM64 on the tablet.
- The words of the user and the knowledge of the architect: a reply changes only what it names, and everything said of a room before stays; a room the user does not want is taken away and stays out until they ask for it again; a wish the brief has no field for is kept in the user's words and shown in the summary; a second light, the facade the windows face, an area of "not less than", the height of a storey, "the other room" and the bathroom of each bedroom are understood. The architect adds what a house of its size usually has, a living room, a storeroom, a laundry, and says so; the dialogue tells the user's words from the program's defaults and never calls the user's words a default. A plain "yes" or "no" to the summary changes nothing in it, and when the model does not answer the words are read without it. The variants of a plan come with their sheet for SikkatuCAD (variants.dxf). On the owner's MiMo-V2.6-Pro the eleven sample briefs, the owner's own description among them, are read with 99.5% of their facts, and a live dialogue went from the owner's description to a confirmed brief and three variants with their sheet. Checked on x86_64 in CI and on ARM64 on the tablet.
- Plan editing and plan checks: the plan is held against the user's own words: the area of the house, a room without windows, windows on the facade named and down to the floor, a second light with its guard and the passages asked for; each wish left undone is named in the user's words under its variant, and an edit that would undo a wish the plan keeps is rolled back. An edit now takes the walls with the rooms: a wall moved, a room resized or two rooms swapped redraw the walls of their storeys, no door or window moves in the world, the outline may step along the grid on every storey at once, the roof follows, and up to twelve edits go as one change judged after the last. The plan check also finds what only a broken plan has: a missing wall, a wall off the height of its storey, an area unlike its contour, a roof off the house, a door into the void, openings on each other or unlike their type; a room shaped like an L is measured by its body. Kitchens of a sketch get the windows their daylight needs. When the language model answers nothing usable, the dialogue goes on and the words are read without it. Every edit of nine sample plans was tried. Checked on x86_64 in CI and on ARM64 on the tablet.
- Plan generator: the plan does what the brief asks. The house reaches the area the user names, its rooms growing within the limits of their kinds; a room two storeys high gets its opening upstairs with a guarded gallery and a second tier of windows; windows go on the facade named, down to the floor, across the sides of the room the user names and over the share of their length asked for; kitchens keep their daylight, and rooms the brief binds share a wall and a storey. When a plan cannot be made, more seeds are tried first, and the answer names the rooms by their names and says what to relax; a house of another area says why; a plot of any shape takes the house where it fits; the storeys are as high as the brief says. The plan goes stale only when what it is made from changes. Each variant lists every wish of the user's words as met, not met or not checked, with their words, and the variants offered differ in earnest. The brief gives a gym, a pool, a sauna and other usual rooms their usual areas, names the areas in its question on the rest of the house, and asks that question once: afterwards the rest goes to larger rooms, as an assumption the summary names. On the owner's MiMo-V2.6-Pro the sample briefs are read again with the new template, and a live dialogue went from the owner's description to a confirmed brief, its variants, the choice and edits. Checked on x86_64 in CI and on ARM64 on the tablet, with the same bytes.
- Sketch: a room closed by a click on its first point or just beside it is closed, a side drawn as an arc is read along the arc, captions written in the escapes of an old code page or with their area on a second line give the right names, and objects of the sketch layers that the reading does not take are named. A drawing in the wrong units says which units would fit, with or without a plot; a drawing in UTM coordinates is read from the corner of its plot, and what is added to it goes where it is drawn. The agent can take away or replace what it drew, by the name of a room or the handle of an object; findings name the rooms by their captions, and SikkatuCAD and Sikkatu give the same codes. A door drawn where two walls meet goes into the wall along its line. Words that only name a room the architect added no longer reopen a confirmed brief, and such a room keeps its area. Checked on x86_64 in CI and on ARM64 on the tablet.
- The languages of the user: a project speaks the language of the user's first words, Russian, English, Chinese, Thai or Spanish as spoken in Mexico, keeps it in the brief and changes it when the user asks; the summary, the questions, the assumptions, the messages, the descriptions of plans and the command line are in it, and the journal repeats each change in its own language. The texts of all five languages are data, one file per language, held by a test to the keys and placeholders of the Russian one, to the words the program reads back and to the script of each language; a sum of money is written with its thousands parted, and a list in Chinese with the Chinese enumeration comma. The model reads the storeys of each language (a Mexican primer piso is asked, not guessed), plots by their width and depth, square feet, rai, ngan, wa and mu, the side the house faces, short counts of rooms, pesos and yuan; without a model the brief is read in all five languages too. Eleven sample briefs in English, Chinese, Thai and Spanish were read by the owner's MiMo-V2.6-Pro, and every language reached the threshold of facts; that model also translated the Chinese and Thai texts back into Russian for a check. Checked on x86_64 in CI and on ARM64 on the tablet.
- Norms, IFC and repository: every plan can now be walked through. A person 800 mm wide goes from the entrance to each room and up each stair, with free floor before a door and at both ends of a stair; this found that no two-storey plan so far, nor the sample houses drawn by hand, could be walked upstairs, and all of them are made anew. The search of the generator sees beforehand what cannot be cut and lets different ideas compete, so the sample briefs score higher and each gets three variants that truly differ, and the owner's house of 500 m² gets variants that do every wish of his description. A terrace has a door from the house, a gym and the halls have windows, a second light its gallery and, in each variant, a form and a size of its own, from an opening over nearly the whole room to an L round a balcony; no bathroom or bedroom is a long tunnel; and what a plan adds is named in the user's language. The norms in the data are those in force: SP 55 with its second change, SP 17 with its fifth, GOST 475-2026. The IFC file carries true north and the place of the house on the map, its walls fill their corners without covering each other, and its rooms have their net areas. The texts of the five languages are corrected by their translation back into Russian. CI may only read the repository, runs its actions by commit and checks every dependency for known vulnerabilities, also once a week. Checked in CI on x86_64 and on ARM64, with the same bytes; the owner rated every variant of the five sample briefs 5 of 5.
- The answer to the variants from SikkatuCAD: the user opens the sheet of the variants in SikkatuCAD, gives them marks, chooses one and writes remarks, also at places of the plan, and Sikkatu reads that answer. The variant chosen goes into the project; a remark comes with its variant, storey, room and point of the plan, so the agent knows what to edit; without a choice the user's own words go into the brief word for word and new variants are made. A mark is an opinion, not a choice: the program never chooses for the user. An answer to another project, of a version not known or to variants of an earlier brief is told apart and said so, the answer stays in the project with its journal line, and a test reads the sheet back the way SikkatuCAD knows it, in all five languages.

Phase 3 is complete.

## Phase 4 — Structural Analysis

Estimated completion: 88%

Phase 4 contains eight work items: the norms as data behind one interface, the frame and the piles, the loads, the analysis with its saved runs, a second calculation by an independent program, the first whole chain with its measurements, the choice and budget of language models, and the plot from a GeoJSON file with the loads the user adds (a water tank, solar panels). The exchange with other analysis programs has moved to phase 6, beside the report for the engineer.

| PR | Work item | Status |
| --- | --- | --- |
| 4.1 | Norm package: materials, loads, combinations, piles | Completed |
| 4.2 | Frame and piles | Completed |
| 4.3 | Loads and their way to the ground | Completed |
| 4.4 | The analysis of the house: solver, runs and results | Completed |
| 4.5 | A second calculation by an independent program | Completed |
| 4.6 | First chain and measurements | Completed |
| 4.7 | Choice of models, budget and tracing | Completed |
| 4.8 | The plot from GeoJSON and loads the user adds | Not started |

### Verified Results

- Norms as data: the strengths and moduli of concrete and reinforcement, the imposed loads by the kind of room, the load factors and the combinations of vertical loads stand in data files, each number with its document, edition and clause, taken from the codes in force in December 2026; a number without a source is not accepted. The seismic accelerations of the Thai standard turn into the points the Russian code works in. The capacity of piles by the site investigation report repeats 546 values of a real report within 0.5 %, and a pile driven into a leader hole is counted too. A new check names every material the norms do not know, and the analysis will not start without it; a release names the norms it was judged by.
- Piles by the code: what a driven pile may carry is the least of four limits: the method of the site investigation report, the load its maker allows, the soil by the tables of the Russian code with its change of August 2026, and the pile itself as a concrete member. The first two already hold their factor of safety and are set against the service load, the other two against the design load. The soil is read from the samples of a report or from its layers, in reports of Thailand, Russia and China: the laboratory goes before the blows, water takes density from a fine sand, fill, peat and flowing clay hold nothing, and a thin hard crust over a soft clay is not taken for a support; where the report does not say what the soil is, there is no load instead of a guess. Eight piles were worked out by a separate calculation, 144 values within 1 %, and 22 samples take the rows of the tables they should; no engineer has signed them yet, and the numbers the codes do not give are marked in the data as assumptions of Sikkatu. The concretes, steels and piles sold in Thailand and Russia are data with their sources, and a grade is never counted stronger than it is.
- The frame from the plan: one operation puts the columns, the beams, the slabs and a foundation on driven piles into the model. Columns stand only where the beams need them, no beam cuts a flight of stairs, the edge of a room two storeys high and the opening of a stair get beams of their own, and under a pitched roof the columns go up to it. The foundation is a raft or separate pile caps, chosen by five rules: the wish of the user, weak ground under the floor, pile caps that would run together, the advice of the site investigation report, the least concrete; the reason is said in plain words, with the concrete of both kinds. All piles of a house have one section, and those by one borehole one length. Five new checks follow every load down to a pile and judge a frame drawn by hand the same way. The 41 houses made from the briefs and the sketches and both samples pass them, and the loads of the columns of the samples add up to the weights of the house. Seven pile groups, 17 choices of a foundation and the frame of a sample agree with a separate calculation; no engineer has signed it yet. Without a report of the ground the frame comes without a foundation, and the dialogue asks for the report. The sizes are preliminary: the analysis comes next.
- Loads and their way to the ground: one operation gathers every load of the house from the plan, the materials and the norms into five cases: the frame with its foundation; the floors, walls and stairs; the roof; people with their furniture; and work on the roof or snow, whichever asks more. Everything is weighed once, by the body the IFC file draws, and every number of a case says what it is made of and where it comes from. The user names what the walls are built of and how much snow falls; where nobody has said it, the answer asks, and the program tells what the same house would weigh with other walls. Then every ton is followed from slab to beam to column down to its pile, by the levers, as an engineer does by hand to check an analysis; the answer says what each column brings to the foundation, which those who drill the boreholes and drive the piles ask for. A release now has, beside the model, a file of loads for SikkatuCAD to draw: areas, lines and points in the coordinates of the model, named by its elements, each load with the numbers it is made of, with the combinations, what goes through each part and what each pile may carry. The loads of a sample agree with a separate calculation within 0.1 %; in the 43 houses made from the briefs, the sketches and the samples all of the weight comes to the piles, and no pile gets more than nine tenths of what it may carry. No engineer has signed it yet. Loads built before a change of the frame, the walls, the site or the norms are marked stale, and the analysis will not start on them.
- The analysis of the house: one operation turns the frame, the foundation and the piles into a calculation scheme and solves it under all of the loads. It gives the forces in every beam, column and slab, what comes to each pile, how far the piles settle, how far floors and beams sag and how far they may. The solver is Sikkatu's own, written for houses: it needs no other program, takes a second or two for a house and gives the same numbers to the last digit on every machine. Until the reinforcement is known, cracked concrete is as soft as the Russian code for monolithic buildings says, and a cracked beam keeps a tenth of its stiffness in torsion; people and furniture stand where they do the most harm. Eleven problems with answers known by hand agree with the theory; the numbers of both sample houses, one on pile caps and one on a raft, agree with a separate calculation within 1 %, the twist of their beams within 5 %. In the 43 houses made from the briefs, the sketches and the samples all of the weight comes to the piles, no pile carries more than nine tenths of what it may, and no floor or beam sags half as far as it may. A new check says when an analysis is out of date, when the piles do not give back the loads, when a pile carries too much or is pulled up, and when a floor sags too far. The dialogue offers the analysis and gives its numbers in plain words. The strength of the beams, columns and slabs themselves is not checked yet: it comes with the reinforcement in phase 5. No engineer has signed the analysis yet.
- A second calculation by an independent program: where suanPan, an open program for the analysis of structures, is at hand (it runs on Linux, so in Operit too, and one script installs it), every house is calculated twice, by Sikkatu and by suanPan, and Sikkatu says whether the two agree. suanPan gets the house as a model of its own, with other kinds of beams and plates and with the loads brought to the joints in another way, so a mistake in either program would show. What every pile carries, how far each part goes down, the forces in every beam and column at their ends and where they bend the most, and the largest moments of every slab are held against each other; a difference larger than two such programs may have is an error said in plain words. The second calculation only watches: the numbers of a house come from the first one and are the same on a machine without suanPan, and when suanPan is not there, hangs or stops on an error, the first calculation stands and the user hears why there is no second. By the formulas of its elements, written again apart from both programs, the two are at most 0.1 % apart for the piles of 43 houses, 0.3 % for how far things go down, 1.1 % for the bending of beams and columns and 8 % for that of slabs. CI installs suanPan as a user does and calculates twelve houses with both programs on x86_64 and on ARM64; it is red when they do not agree. The file of loads for SikkatuCAD now names every combination in words of the user's language and says by the axes and the storey where each load and each part of the frame is.
- The first whole chain: a house goes the whole way by itself, from the words of the client to what its piles carry, and the program makes the checks an engineer makes before he believes an analysis. The piles must give back what lies on the house, case by case and in the same place; what every column brings down is held against a count by hand, floor by floor, and where the two are far apart the user is told. The largest forces are now read at the faces of the columns, the beams and the piles, where the norms choose reinforcement, and not at their axes, where they grow without end the finer a slab is cut. A release has a third file beside the model, the results for SikkatuCAD to draw: what the analysis says, in sentences, each with the part of the house it is of; then how the house sags, the forces along every beam and column, the moments of the slabs, what every pile carries, and the largest numbers with their places and the loads they come from. An analysis of a house that has changed since, or one that cannot be believed, does not go out, and the release says why. CI takes twelve houses this way on x86_64 and on ARM64, each of them twice: the files must be the same to the last byte, and with every rectangle of the slabs cut into four the piles may change by 1 % at most, the bending of beams by 5 %, their shear and the slabs by 8 %; they change by 0.04 %, 2.4 %, 4.3 % and 6.3 %. A house takes up to three seconds, its plan included; the largest, 577 tonnes on 57 piles, takes half a minute, and all but one second of it goes to the plan. The calculation needs up to 210 MiB of memory. What suanPan itself answers about a sample is now kept among the reference files. No engineer has signed the analysis yet.
- Models, budget and tracing: each kind of work of the language model (reading the user's words and documents, reading pages from pictures, the replies of the dialogue, connected text) can have a model of its own, with its temperature and its token limit, in one file the program reads again at every request. The user can say how many tokens a project may spend. Everything the model charges for is counted, its cache and its thinking included, from the answers the project keeps, so the sum is right after a crash and with several programs at work. Once the limit is spent nothing more goes to the network: answers on record still serve, work without the model goes on, and the dialogue leaves the plan in its best state, says what was spent, and goes on from the same words as soon as the limit is raised. No answer that was paid for is lost: a reading of a long report that was killed halfway goes on from where it stopped. A trace keeps what the program did in a session and how long it took: operations, checks, requests to the model, what the gates stopped; no words of the user are in it, and it may be deleted at any time. `sikkatu trace summary` adds it up in the language of the project: where the time and the tokens went, and what was begun and never finished, so a program that hangs shows what it hangs on.

Phase 4 is not yet complete.

## Phase 6 — Engineering Analysis and Documentation

Estimated completion: 9%

Phase 6 contains eleven work items: the modes of vibration, wind and earthquake, deflections and cracks, the sheets of drawings, the calculation report, the ways other programs work with Sikkatu (a server over HTTP, the MCP protocol, Operit and SikkatuCAD), and the exchange with other analysis programs, for an engineer who wants to check the house in a familiar one. The server, MCP, Operit and SikkatuCAD do not depend on the calculation and go ahead of it.

| PR | Work item | Status |
| --- | --- | --- |
| 6.1 | Solver: modes of vibration | Not started |
| 6.2 | Wind and earthquake | Not started |
| 6.3 | Deflections and cracks | Not started |
| 6.4 | Drawings: the base, architectural sheets, setting out | Not started |
| 6.5 | Drawings: frame and reinforcement | Not started |
| 6.6 | Calculation report | Not started |
| 6.7 | HTTP server | Completed |
| 6.8 | MCP server | Completed |
| 6.9 | Connection to Operit | Not started |
| 6.10 | Exchange with SikkatuCAD | Not started |
| 6.11 | Exchange with other analysis programs (optional) | Not started |

### Verified Results

- HTTP server: programs of the same device, the assistant in Operit first of all, can work with a project without the terminal. `sikkatu serve` answers this device alone, and only a program that has its token (`sikkatu token new` makes one and prints it nowhere); a page opened in a browser is refused. A call goes through the same entrance, gates and journal as a command, and its reply is the same byte for byte; the caller is always the agent, so what cannot be undone still waits for the person. A long operation keeps no program waiting: it runs by itself, the program asks how it stands or asks it to stop, and when the connection breaks nothing is lost. The changes are made one after another, so the server needs little memory however many calls come at once. A call sent again under the same number is not made twice, and one made with an old picture of the project in mind is refused when the model has changed since. A sketch or a report is sent ahead and gets into the project only with the operation that reads it; the files of a release are given out with their checksums. The server also gives out the rules an agent works by.
- MCP server: any program with a language model that can connect servers of the Model Context Protocol, an assistant in a chat or an editor of code, can design a house with Sikkatu. It finds the operations as its tools, the state of a project as something to read, and the rules of work as prompts and skills. The program starts `sikkatu mcp` by itself or asks the server that is running already. Programs with the revision of the protocol of 2026-07-28 and with those before it are answered the same; the server was checked with the official test suite of the protocol and with its official clients in three languages of programming, the one inside Operit among them. A tool goes through the same entrance, gates and journal as a command, and its reply is the same byte for byte; whether it changes a project, and what has to be right for that, it says beforehand. A tool answers within 45 seconds, since many programs wait no longer than a minute: what takes more time goes on as a job, and the program asks how it ended. The job is not lost even when the program stops the server and starts another one.

Phase 6 is not yet complete.

## Current Development Stage

Phase 4 — Structural Analysis
