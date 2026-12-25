# Sikkatu in Operit

[Operit](https://github.com/AAswordman/Operit) is an Android application in which a language
model calls tools. With the package of this repository it designs houses: you talk, the model
calls the operations of Sikkatu, and the house stands beside the conversation. All of it runs
on the tablet; the only thing that goes outside is what you say to the model you chose, and the
pages of a soil report you have it read.

What the package brings:

- **The screen "Sikkatu"** in the side menu: the conversation, and beside it the house as it is
  now. Its plan by storeys, the plot, the variants to choose from, the piles by their load, what
  is wrong with it, what was changed, by whom and why, with a way back, and its files. The next
  step is one button. Touch a room and say what to change in it; touch the side of the plot where
  the road is. Whatever you press is said into the conversation in plain words, so the model does
  it and you see what was asked. On a narrow screen the house covers the conversation; the cross
  puts it away.
- **The house in three dimensions,** tab **3D** of the same screen: from outside, or a storey
  without its roof, turned by a finger, brought nearer by two. A variant can be looked at like
  that before you take it. Once the loads are built it shows the way of the weight down to the
  piles, after the analysis how much of the strength is taken and where it sags. Touch a wall, a
  column or a pile: the screen says what it carries, and you say what to change.
- **The soil report in PDF, read for you.** Attach it as it came from the laboratory; Sikkatu
  asks you only about what does not agree in it: [below](#the-soil-report).
- **SikkatuCAD beside it.** One button opens the house in SikkatuCAD, and what you make there
  comes back by itself: [below](#sikkatucad).
- **The house in an answer.** Where the model writes `<sikkatu project="NAME"></sikkatu>` on a
  line of its own, the plan stands there; the variants can be compared and taken right in it.
  With `look="house"`, `way`, `piles`, `used` or `sag` in it the house stands there in three
  dimensions.
- **The tools.** Every operation that is open to a model is a tool: `plan.generate` is
  `sikkatu:plan_generate`. Four more belong to the package: `sikkatu:skill` (how a stage of the
  work is done), `sikkatu:job` (how a long operation ended), `sikkatu:upload` (a file of yours:
  a plot from a map in KML, KMZ or GeoJSON, a sketch in DXF, a soil report in PDF) and
  `sikkatu:save` (the finished files into the folder Download).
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

A newer build: delete the plugin in the Package Manager, import the new file, switch it on.
Operit takes no second plugin of the same name, so the old one has to go first. The houses are
not in the plugin and stay.

The first time the model calls a tool, Operit asks whether it may. "Always allow" does no harm
for the tools of `sikkatu`: nothing that deletes a house is among them, and the last twenty
changes can be taken back.
In the Tool Permissions of Operit forbid the model the terminal (`super_admin:terminal`,
`super_admin:shell`): through it a model could go round the checks of Sikkatu. The package
itself does not need that permission.

## The soil report

Attach the PDF to the conversation, or press **Attach a file** on the screen "Sikkatu", and say
"read it". From then on:

- **The model you chose in Operit reads it,** twice, the second time from the last page back and
  asked in other words. The program compares the two, converts the units and checks the sums of
  the report itself; the model only copies what is printed. Nothing has to be set for that.
- **It takes some minutes** for a long report: one of 74 pages is about 140 questions to the
  model, and costs what so many answers cost. The screen shows how far it is. You can leave
  Operit in the background, not close it.
- **You are asked about the discrepancies,** each with its page: a sum that does not come out, a
  borehole that is named and not there, a number the two readings see otherwise. The answers and
  the soil go into the project, and the foundation can be designed.
- **What could not be read is told with its pages.** Ask for the report to be read again: only
  what is missing is.

A page that is a picture (a scan, a photograph of a sheet) needs a model that sees pictures:
either the one you talk to, with pictures switched on in its settings, or the one Operit has for
recognising images. Without one those pages are passed over, and you are told which.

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

The model can do the same when you say so: "show in SikkatuCAD where the weight goes".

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
| the files you saved | `Download/Sikkatu/<project>/` on the tablet |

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
| the exchange with SikkatuCAD did not work | it says why: the application is closed, its HTTP is off, or it has a new token. Open it, and link it again if need be |
| the language model is not available | it says why, in the words of Operit: no connection, a wrong key, nothing left on the account. Put it right and ask for the report to be read again: what was read is kept |
| every page of the report is a picture | choose a model that sees pictures, or ask the laboratory for the PDF with text in it |
| the operation is still running | nothing: the model asks for its end by `sikkatu:job`; the screen shows it, with a button to stop it |
| the answer did not come, and the server was started again since | the model reads the journal (`sikkatu:ops_log`) and sees whether the change was made |

The end of `/root/.sikkatu/serve.log` tells what the server did last.

## Without the screen, without the package

Beside `sikkatu.toolpkg` the same address has `sikkatu.js`, the package as one file (Package
Manager, tab **Scripts**): the same tools, no screen, no house in an answer, and the program has
to be in the Linux of Operit already. That is `sikkatu-linux-arm64.gz`, for any Linux on ARM64
with glibc 2.35 or newer; `SHA256SUMS` has the sums of all three.

The last resort, and the way to see what the matter is, is the terminal of Operit itself:

```
/root/.sikkatu/bin/sikkatu call project.status --project /root/.sikkatu/projects/house --as-agent
```

Operit can also reach Sikkatu over MCP: [operit-mcp.md](operit-mcp.md).

## How it is made

`cargo xtask operit-pkg` writes `dist/operit/sikkatu.toolpkg` and `dist/operit/sikkatu.js`;
`--program FILE` puts a program for Linux into the archive, with the licences of all it is built
from. `.github/workflows/operit.yml` does that on ARM64 after every change of `main` and puts
the result where the link above leads.

- The tools are made from the registry of operations (`sikkatu_api::tools`), so the package and
  the server cannot part: the test `operit_pkg_matches_catalog` compares the two. The words are
  in `data/messages_<lang>.json`, the object `operit`, the scripts in `xtask/src/operit/`.
- A tool is one request: `POST /tools/NAME?wait=50` with the arguments, the project and the
  reason in one object. What takes longer comes back as a job, and the package waits for it,
  ten minutes at most, before it gives the number of the job to the model.
- An operation that needs a language model borrows the one of the conversation
  (`sikkatu-api/src/lent.rs`): the call says with `lends=MODEL&take=N` that it has one, the job
  comes back with questions (`asks`), the package puts them to the model by `Tools.Chat.call`, N
  at a time, and brings the answers to `/jobs/JOB/answers/N`. The server knows no key and no
  provider; what it asks, and that it is asked well, is its own business, and every answer goes
  into the journal of the project as that of any other model. Such a call is waited for up to 25
  minutes, and `sikkatu:job` goes on with it.
- Every call carries an `Idempotency-Key`. When an answer is lost, the package asks for it again
  by that key and the operation is not made twice. When the server was started anew meanwhile
  (`run` of `GET /health` tells), the key says nothing any more, and the model is told so.
- The server is started when nobody answers. Its `/health` tells which package it was started
  by; when that is another one, the package ends it, unless a call is at work, and starts the
  program it brought.
- The page is served by the server: `GET /view`, with a key after `#` that opens nothing but
  what is shown and the link to SikkatuCAD (`GET /view/key` gives it to who has the token). The
  page changes nothing itself. What it cannot do in a browser it asks of the program around it,
  the object `SikkatuHost`; the head of `sikkatu-api/src/view/app.js` says what that is, and
  another program can show the page the same way.
- The house in three dimensions is drawn by the core of SikkatuCAD, the library `cadbridge`,
  inside the program (feature `cad-lib`): the page asks for a picture from where the eye is
  (`GET /view/solid/PROJECT`) and gets the next one before the finger has gone far. A program
  built without it has the tab with the button to SikkatuCAD alone.
- The server keeps SikkatuCAD at one with the project that is looked at or was called last, over
  the HTTP API of SikkatuCAD (`sikkatu-ops/src/exchange.rs`, `edits.rs`). The operations behind
  it are `out.publish` and `edits.fetch`.
- The test `operit_run` runs the scripts in QuickJS, the engine of Operit, with stand-ins for
  what Operit gives them, against the real program.
