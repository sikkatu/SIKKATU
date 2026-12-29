# Sikkatu in Operit

[Operit](https://github.com/AAswordman/Operit) is an Android application in which a language
model calls tools. With the package of this repository it designs houses: you talk, the model
calls the operations of Sikkatu, and the house stands beside the conversation. All of it runs
on the tablet; the only thing that goes outside is what you say to the model you chose, the
pages of a soil report or of a maker's document you have it read, the words by which such a
document is looked for on the internet, and which weather station is asked for its climate.

What the package brings:

- **The screen "Sikkatu"** in the side menu: the conversation, and beside it the house as it is
  now. Its plan by storeys, the plot, the variants to choose from, the piles by their load, what
  is wrong with it (a room by its name, a column by the axes beside the plan), what was changed,
  by whom and why, with a way back, its drawings and its files. The next step is one button.
  Touch a room and say what to change in it; touch the side of the plot where the road is.
  Whatever you press is said into the conversation in plain words, so the model does it and you
  see what was asked. On a narrow screen the house covers the conversation; the cross puts it
  away.
- **As many houses as you like.** **+** on the screen begins another one: write how you see it,
  or take the words of the last one. The menu **⋮** has them all: look at another one, or delete
  one. The house you deleted last can be had back, until you delete the next. No model can do
  that, only you.
- **The house in three dimensions,** tab **3D** of the same screen: from outside, or a storey
  without its roof, turned by a finger, brought nearer by two. A variant can be looked at like
  that before you take it. Once the loads are built it shows the way of the weight down to the
  piles, after the analysis how much of the strength is taken and where it sags. **Rafters** takes
  the covering off the roof and colours every rafter by how much of its strength is taken. Touch a
  wall, a column, a pile or a rafter: the screen says what it carries, and you say what to change.
- **The drawings to build by,** tab **Drawings** of the same screen: those of the roof as soon as
  the rafters are worked out; those of the whole house, its plans, sides and sections, its doors
  and windows and its place on the plot, once its files are made. Two fingers bring a sheet
  nearer. Touch the number of another sheet, or the mark of a rafter, and you are there: where it
  lies, how it is cut, how it is joined, where it is in the house. **All sheets** is one PDF of
  their true size, to print or to send to whoever builds; one sheet can be had by itself.
- **The soil report in PDF, read for you.** Attach it as it came from the laboratory; Sikkatu
  asks you only about what does not agree in it: [below](#the-soil-report).
- **The data of the equipment, from the documents of its makers.** Air conditioning that heats
  the water too, air inlets, copper and drain pipes, a tank: Sikkatu finds the document or takes
  yours, reads its tables, and you settle beside its page what is in doubt:
  [below](#the-documents-of-makers).
- **How much cooling every room needs,** by the climate of the plot and by what the house is made
  of, and what better windows or more insulation would save: [below](#the-cooling).
- **Air conditioners chosen for the house,** every one with its place: up to three ways, to be seen
  on the plan before you take one: [below](#the-air-conditioners).
- **SikkatuCAD beside it.** One button opens the house in SikkatuCAD, and what you make there
  comes back by itself: [below](#sikkatucad).
- **The house in an answer.** Where the model writes `<sikkatu project="NAME"></sikkatu>` on a
  line of its own, the plan stands there; the variants can be compared and taken right in it.
  With `look="house"`, `roof`, `way`, `piles`, `used` or `sag` in it the house stands there in
  three dimensions, with the number of a sheet, `look="R-03"`, that sheet.
- **The tools.** Every operation that is open to a model is a tool: `plan.generate` is
  `sikkatu:plan_generate`. Five more belong to the package: `sikkatu:skill` (how a stage of the
  work is done), `sikkatu:job` (how a long operation ended), `sikkatu:upload` (a file of yours:
  a plot from a map in KML, KMZ or GeoJSON, a sketch in DXF, a soil report or a document of a
  maker in PDF), `sikkatu:save` (the finished files into the folder Download, the drawings as one
  PDF among them) and `sikkatu:more_room` (a larger limit for the answers of your model, when you
  agree: [below](#the-soil-report)). What concerns the equipment of the house is in a second
  package that comes with the first, `sikkatu_services`: `sikkatu_services:vendor_ingest`. Three of
  its tools are its own: `search` (documents on the internet), `fetch` (a PDF from there) and
  `climate` (the weather station nearest to the plot).
- **The program itself,** for Linux on ARM64, with the core of SikkatuCAD in it, which draws the
  house and checks its files. The package puts it into the Linux of Operit and starts its server
  when it is needed. Nothing is built on the tablet.

The package speaks Russian, English, Chinese, Thai and Spanish, by the language of the tablet.
It is written for Operit 1.12.2.

## Installing

1. Open the terminal of Operit once and wait until its Linux is there.
2. Take the newest build, about 32 MB:
   <https://github.com/sikkatu/SIKKATU/releases/download/operit/sikkatu.toolpkg>
3. In Operit open the Package Manager, the tab **Plugins**, press **+** and choose the file.
   Then switch the plugin on.
4. Open **Sikkatu** in the side menu. The first time it puts the program in its place, which
   can take a minute. Then say what house you want.

A newer build: delete the plugin in the Package Manager, import the new file, switch it on, open
**Sikkatu** again. Operit takes no second plugin of the same name, so the old one has to go
first. Nothing has to be restarted. The houses are not in the plugin and stay.

The first time the model calls a tool, Operit asks whether it may. "Always allow" does no harm
for the tools of `sikkatu` and `sikkatu_services`: nothing that deletes a house is among them, the
last twenty changes can be taken back, and what a maker's document says only you confirm.
In the Tool Permissions of Operit forbid the model the terminal (`super_admin:terminal`,
`super_admin:shell`): through it a model could go round the checks of Sikkatu. The package
itself does not need that permission.

## The soil report

Attach the PDF to the conversation, or press **Attach a file** on the screen "Sikkatu", and say
"read it". From then on:

- **The program takes the numbers itself.** It finds the tables of the PDF and the logs of the
  boreholes by where their words and lines stand, whatever the language and the laboratory, and
  no model copies a number from them. The model you chose in Operit says what each column is,
  whose table it is and what the text says; it is asked twice, in other words, and the program
  compares the two, converts the units and checks the sums of the report. A table the model
  cannot name by its columns, and a page that is a picture, it writes out itself, twice as well.
- **It takes a few minutes.** One report of 74 pages is a dozen questions to the model; one that
  is scanned is one or two for each sheet. The screen shows how far it is. You can leave Operit in
  the background, not close it.
- **The model needs room to think.** In the settings of the model in Operit, **Max tokens** is the
  limit of one answer, and what a model thinks before it writes counts in it: leave it switched
  off, or set 32000. With 4096 such a model may think until the limit and say nothing. Sikkatu
  then stops at once and says so, and when you agree it sets the limit itself; it holds for your
  conversations too, and the model tells you what it was.
- **You are asked about the discrepancies,** each with its page: a sum that does not come out, a
  borehole that is named and not there, a number the two readings see otherwise. The answers and
  the soil go into the project, and the foundation can be designed.
- **What could not be read is told with its pages.** Ask for the report to be read again: only
  what is missing is.

Reports are printed in as many ways as there are countries, and the program knows many of them:
depths from the ground or levels over the sea, layers by their numbers or by the names of their
soil, their bottoms alone or their thickness, ranges, metres or feet, a comma or a point. What it
had to take by a rule, because the report does not say it, is told with its page.

A page that is a picture (a scan, a photograph of a sheet) needs a model that sees pictures:
either the one you talk to, with pictures switched on in its settings, or the one Operit has for
recognising images. Without one those pages are passed over, and you are told which. The pictures
of a report with text in it, its photos and plans, are looked at only when nothing else tells what
some borehole went through. A file that asks for a password has to be saved without one.

## The documents of makers

An air conditioner, a hydro module for hot water, a pipe or a tank is chosen by the numbers its
maker prints: capacities at your outdoor temperature, sizes of pipes, how long they may be. They
are in his engineering data, a PDF of twenty to two hundred pages. Say "find the documents for the
air conditioning with hot water", or press **Find makers' documents** in the menu **⋮** of the
screen, or attach a PDF of your own. From then on:

- **It is looked for where makers keep it.** Sikkatu knows some documents by their addresses, those
  of a VRF system with a hydro module for hot water first of all, and which of them work together.
  Others the model searches for on the internet and brings into the project by itself.
- **The program takes the numbers itself,** as from a soil report: it finds the tables by where their
  lines and words stand, and reads a chart of straight lines from its drawing. The model you chose
  says only what each row and column is. What two ways of reading do not find alike is not taken; it
  waits for you. A curve that has no table beside it is named with its page.
- **You settle it on the screen, tab Makers' data.** The page of the document stands there as it is
  printed, and the value in question is marked on it. Choose which reading is right, write another
  one, or say that there is none. **Skip** leaves a question for later, and **Remove this entry**
  takes out the whole of what is no thing at all, when you say so once more: the program may have
  taken a word for the name of a unit. Any other value can be looked at in its place and put right
  too. Pages with numbers that do not show what they are of are named.
- **You confirm it, and nobody else can.** No tool of the model does it. Until then nothing is
  calculated by the data, and when a value is changed afterwards they have to be confirmed again.
- **What the document does not say is named,** and no number is made up for it. Add another document
  of the same equipment to the same data: where the two print different numbers, you are asked.
- **A document can be read again.** Say "read the document of the drain pipes again" while its data
  are a draft: the answers of the model are kept in the project, so it takes seconds, and what you
  have settled stays.

Makers err as well: in one manual the same unit has 28 kW in one table and 28.5 kW in another. Such
places are named with both pages. A misprint the size of a copper tube gives away, so many litres in
a metre of it, is left out without a question.

A document that is all pictures has no numbers the program can take. Look for another edition of it:
the ones of makers have text in them. A leaflet or a catalogue has too few numbers as a rule;
"engineering data", "technical manual" and "data book" are the words to search for.

## The cooling

An air conditioner is chosen by the heat it has to take out of the house, not by square metres. Once
there is a plan, say "how much cooling do the rooms need", or press **How much cooling is needed** in
the menu **⋮** of the screen. From then on:

- **The climate is that of the plot.** Sikkatu finds the weather station nearest to it among some
  17,000 of the whole world and takes its days of design, the hottest and the dampest of every month.
  A plot that has no place on the map yet is looked for by the town you name.
- **The house is reckoned as it stands:** through every wall, window and roof, hour by hour, with the
  sun from every side, the shade of the eaves, of the storey above and of the house's own walls, what
  the walls and slabs keep until the evening, people, light and the kitchen, and the air that comes
  from outside. A room that is not cooled gets as warm as it gets.
- **You hear what it is made of.** The rooms with the most, at which hour, what brings the heat in,
  and what better glass, a light roof or more insulation would save.
- **What nobody has said is taken as usual, and named:** the glass of the windows, how thick the
  insulation of the roof is, how dark the walls are. Say what you have, or that the usual is right;
  until then the numbers are a first estimate, and the files with an air conditioner chosen by them
  are not made.
- **It stands beside the rooms,** tab **Rooms**: the kilowatts of each and of the whole house. When the
  house changes the screen says that the numbers are of the house as it was.

Without the internet a guess by the square metre can be had, and it is called a guess everywhere.

## The air conditioners

Once the rooms have their loads, the house its frame, and you have confirmed the documents of a maker,
say "choose the air conditioners", or press the button under the rooms.

- **Every room gets the smallest unit that is enough** for its own worst hour with a tenth in reserve,
  for all of the heat and for the part of it that warms the air. A unit too strong cools a room at
  once, stops, and leaves it damp. The numbers are those of the maker's table for your air inside and
  outside, not those of its cover.
- **Every machine has its place.** Units out of sight hang over a lowered ceiling, and the ceiling of a
  room stays at 2.5 m, that of a strip along one wall at 2.3 m. Wall units keep clear of beams, doors
  and windows. The boxes that switch the units (MS) go over a corridor or a bathroom, never over a bed.
  The outdoor unit stands by a wall with the room around it the maker asks for, first of all where it
  is heard least at the windows.
- **The night is reckoned by itself.** No outdoor unit can work as weakly as one likes: the smallest of
  the large series stops at about a third of its power. When the bedrooms alone are cooled, such a
  unit runs and stops by turns, and they get now cooler, now warmer and damper. Sikkatu holds what
  your bedrooms need at night against the least the unit can do and says so before you buy it. Where
  you have the documents of a small series as well, the bedrooms get a small system of their own.
- **There are up to three ways to choose from:** out of sight or on the walls, one system for the house
  or one for every storey. Each of them says what speaks against it: a bedroom louder than it should
  be, a small room with much refrigerant about, a ceiling lower than you wanted.
- **You are offered what your documents have.** Every kind of indoor unit has a manual of its own:
  with that of the wall units alone nothing can be hidden, and Sikkatu says which one to add. The
  boxes that switch the units and the rules of the pipes are as a rule in the manual of the outdoor
  unit: ask for it to be read for them as well. A size of which a manual leaves something out is
  passed over, and the others are chosen from. How much free ground an outdoor unit needs is mostly
  only drawn; where Sikkatu does not know the drawing it leaves what is usual and asks you to compare.
- **Look before you take.** **Show on the plan** draws the machines of a way on the plan, and the
  numbers under it try the other places of the outdoor unit. **Take this one** writes them into the
  project; touch a machine on the plan, and the screen says what it is. Whatever you take later goes in
  the place of the first.
- **Say what you want otherwise:** another kind of unit in a room, or none; two systems for two parts of
  the house; where in the yard the outdoor unit is to stand.

A small house may need less than the smallest outdoor unit of a series gives. Sikkatu says so with the
numbers and takes no units your rooms do not need to fill the gap: look for the documents of a smaller
series then.

The pipes, their sizes and the refrigerant come next. Until then their length is taken from place to
place, along the walls.

## SikkatuCAD

[SikkatuCAD](https://github.com/sikkatu/SikkatuCAD) is an application for the same tablet. It
shows the house on the whole screen, with the loads and the analysis over it, measures, cuts and
prints it, and there you draw a sketch and change the model by hand. Take release 1.5.0 or newer.

Link the two once:

1. The screen "Sikkatu", tab **3D**, button **SikkatuCAD**. A small window says what to do.
2. In SikkatuCAD open **Settings** → **API for agents**, switch on **HTTP on 127.0.0.1:8765**,
   and under the word **Token** tap **Copy**.
3. Back in Operit tap **Paste the token**. From now on it holds for every house.

From then on, by itself:

- **The house goes there** a moment after it has changed, into a folder of its name in the
  **Inbox** of SikkatuCAD, with its loads, its analysis and the sheet of the variants. Until the
  release is made it is marked as a draft. The button opens it, beside Operit on a wide tablet.
- **What you make there comes back** within seconds, while the screen "Sikkatu" is open: a sketch
  you sent to Sikkatu, your answer to the variants, your notes on the model, a wall you moved.
  The screen offers to go on from there. The walls you moved are moved in the project as well,
  to the nearest 100 mm, and checked there; of an edit for which Sikkatu has no operation yet
  the model tells you so. A note that was dealt with is answered in SikkatuCAD and closed.
- **Nothing of yours is deleted there.** Sikkatu only takes away files it has sent itself.

The model can do the same when you say so: "show in SikkatuCAD where the weight goes", "open the
sheet R-03 in SikkatuCAD".

SikkatuCAD has to be running for that; its notification tells that its HTTP is on. The token
stands in one file of the Linux of Operit that only you can read, and goes to no answer, no
journal and no model.

## Where things are

| what | where |
| --- | --- |
| the houses, a folder each | `/root/.sikkatu/projects/` in the Linux of Operit |
| the program | `/root/.sikkatu/bin/sikkatu` |
| the token of the server | `/root/.sikkatu/token` |
| the token of SikkatuCAD | `/root/.sikkatu/cad.json` |
| what the server did | `/root/.sikkatu/serve.log` |
| the letters of Chinese for drawings on paper, a copy of those of the tablet | `/root/.sikkatu/fonts/` |
| the files you saved | `Download/Sikkatu/<project>/` on the tablet |

A house is deleted in the menu **⋮** of the screen. The last one waits in the folder `.deleted`
beside the others, until the next one is deleted.

Whoever removes the Linux of Operit removes the houses with it. A copy, made in its terminal:

```
cp -r /root/.sikkatu/projects /sdcard/Download/Sikkatu-projects
```

Work with the houses where they are: the shared storage of Android has no file locks.

## Settings

The gear of the Package Manager, group `sikkatu`. Nothing has to be set.

| variable | what it is | usually |
| --- | --- | --- |
| `SIKKATU_URL` | where the server answers; only an address of this device is taken | `http://127.0.0.1:8790` |
| `SIKKATU_TOKEN` | its token | read from the file `token` |
| `SIKKATU_HOME` | the folder of Sikkatu in the Linux of Operit | `/root/.sikkatu` |
| `SIKKATU_BIN` | another program `sikkatu` | the one the package brought |
| `SIKKATU_LLM` | the model of the server itself: `live` or `off` | as `inputs/local/llm.json` of the project says |

The server needs no model of its own here: the one you talk to reads your words, and a soil
report as well. A project that has one in its `inputs/local/llm.json` uses that.

## When it does not work

| it says | what to do |
| --- | --- |
| the Linux in Operit did not answer | open the terminal of Operit, wait until it is ready, try again |
| there is no program `sikkatu` in the Linux of Operit | only the file `sikkatu.js` was imported, which has no program in it: import `sikkatu.toolpkg` |
| the server did not accept the token | another program answers at this address, or `SIKKATU_TOKEN` is an old one: empty it |
| the port is taken | set another one in `SIKKATU_URL` |
| the screen has lost Operit | the plugin was replaced or switched off while the screen was open. Open any other screen in the menu of Operit and come back |
| the exchange with SikkatuCAD did not work | it says why: the application is closed, its HTTP is off, or it has a new token. Open it, and link it again if need be |
| the language model is not available | it says why, in the words of Operit: no connection, a wrong key, nothing left on the account. Put it right and ask for the report to be read again: what was read is kept |
| the language model spent the whole limit of its answer on thinking | say yes when the model offers to raise the limit, or set **Max tokens** to 32000 yourself in the settings of the model in Operit; then ask for the report to be read again: what was read is kept |
| every page of the report is a picture | choose a model that sees pictures, or ask the laboratory for the PDF with text in it |
| the search on the internet did not answer | the page of the search is closed to programs for now, or there is no connection. Find the PDF of the maker yourself and attach it to the conversation |
| the file of the weather station did not come | there is no connection, or its site is closed for now. Try later, or find the file of your town on climate.onebuilding.org yourself, a zip, and attach it to the conversation |
| at an address there is a page and no PDF | the site shows the file on a page of its own, or asks for something first. Open it, download the PDF and attach it |
| the document itself is not in the project | its data came as a finished file, and there is no page to show. The numbers are there all the same |
| the sheets cannot be put on paper: no font with their letters | the tablet keeps its Chinese font elsewhere: put one, Noto Sans CJK for one, into `/root/.sikkatu/fonts/` in the Linux of Operit, then restart Operit |
| the operation is still running | nothing: the model asks for its end by `sikkatu:job`; the screen shows it, with a button to stop it |
| the answer did not come, and the server was started again since | the model reads the journal (`sikkatu:ops_log`) and sees whether the change was made |

The end of `/root/.sikkatu/serve.log` tells what the server did last.

## Without the screen, without the package

Beside `sikkatu.toolpkg` the same address has `sikkatu.js` and `sikkatu_services.js`, the two
packages as one file each (Package Manager, tab **Scripts**): the same tools, no screen, no house in
an answer, and the program has to be in the Linux of Operit already. That is
`sikkatu-linux-arm64.gz`, for any Linux on ARM64 with glibc 2.35 or newer; `SHA256SUMS` has the
sums of all of them.

The last resort, and the way to see what the matter is, is the terminal of Operit itself:

```
/root/.sikkatu/bin/sikkatu call project.status --project /root/.sikkatu/projects/house --as-agent
```

Operit can also reach Sikkatu over MCP: [operit-mcp.md](operit-mcp.md).

## How it is made

`cargo xtask operit-pkg` writes `dist/operit/sikkatu.toolpkg`, `dist/operit/sikkatu.js` and
`dist/operit/sikkatu_services.js`;
`--program FILE` puts a program for Linux into the archive, with the licences of all it is built
from. `.github/workflows/operit.yml` does that on ARM64 after every change of `main` and puts
the result where the link above leads.

- The tools are made from the registry of operations (`sikkatu_api::tools`), so the package and
  the server cannot part: the test `operit_pkg_matches_catalog` compares the two. The words are
  in `data/messages_<lang>.json`, the object `operit`, the scripts in `xtask/src/operit/`.
- A model takes a package up whole, and Operit gives it some 64,000 letters of one at most. So the
  equipment of a house has a package of its own (`PACKAGES` in `xtask/src/operit.rs`); the test
  `operit_model_reads_the_package_whole` measures both in every language.
- The internet is asked by the package alone (`search`, `fetch` and `climate` in `kit.js`), with the
  means of Operit: the server of Sikkatu asks nobody but SikkatuCAD and a model it has been given.
  For the climate the program says what to bring next, a list of stations or the file of one
  (`next` in the answer of `mep.climate`), and the package brings it until nothing is wanted.
- A tool is one request: `POST /tools/NAME?wait=50` with the arguments, the project and the
  reason in one object. What takes longer comes back as a job, and the package waits for it,
  ten minutes at most, before it gives the number of the job to the model.
- An operation that needs a language model borrows the one of the conversation
  (`sikkatu-api/src/lent.rs`): the call says with `lends=MODEL&take=N` that it has one, the job
  comes back with questions (`asks`), the package puts them to the model by `Tools.Chat.call`, N
  at a time, and brings the answers to `/jobs/JOB/answers/N`. The server knows no key and no
  provider; what it asks, and that it is asked well, is its own business, and every answer goes
  into the journal of the project as that of any other model. Such a call is waited for up to 25
  minutes, and `sikkatu:job` goes on with it. A question nobody has answered in a quarter of an hour
  is asked once more, and an answer that comes later still answers it, or the same question of the
  next call.
- Every call carries an `Idempotency-Key`. When an answer is lost, the package asks for it again
  by that key and the operation is not made twice. When the server was started anew meanwhile
  (`run` of `GET /health` tells), the key says nothing any more, and the model is told so.
- The server is started when nobody answers. Its `/health` tells which package it was started
  by; when that is another one, the package ends it, unless a call is at work, and starts the
  program it brought.
- The page is served by the server: `GET /view`, with a key after `#` (`GET /view/key` gives it
  to who has the token) that makes no call. It opens what is shown, the link to SikkatuCAD, and
  the business of the user alone: which house is looked at, that one is deleted
  (`DELETE /view/house/PROJECT`) or had back. The token does not open that, since whoever has it
  is the agent. In a house the page changes nothing itself but the data of makers, which are the
  user's to settle: `POST /view/pack/PROJECT/PACK` calls `vendor.set` and `vendor.confirm`, closed
  to agents, in his name. What it cannot do in a browser it
  asks of the program around it, the object `SikkatuHost`; the head of
  `sikkatu-api/src/view/app.js` says what that is, and another program can show the page the
  same way.
- The screen is not one that Operit keeps (`keepAlive`). Operit ends the scripts of a plugin that
  is switched off or replaced, and a kept screen goes on with the ended ones: whatever is pressed
  there says "JsEngine already destroyed", as often as the screen is opened. Opened anew each
  time, it has the scripts of the plugin that is there. The house is with the server and the
  conversation with Operit, so nothing is lost by it.
- The house in three dimensions is drawn by the core of SikkatuCAD, the library `cadbridge`,
  inside the program (feature `cad-lib`): the page asks for a picture from where the eye is
  (`GET /view/solid/PROJECT`) and gets the next one before the finger has gone far. A program
  built without it has the tab with the button to SikkatuCAD alone.
- The server keeps SikkatuCAD at one with the project that is looked at or was called last, over
  the HTTP API of SikkatuCAD (`sikkatu-ops/src/exchange.rs`, `edits.rs`). The operations behind
  it are `out.publish` and `edits.fetch`.
- The test `operit_run` runs the scripts in QuickJS, the engine of Operit, with stand-ins for
  what Operit gives them, against the real program.
