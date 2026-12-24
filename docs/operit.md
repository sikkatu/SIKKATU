# Sikkatu in Operit

[Operit](https://github.com/AAswordman/Operit) is an Android application in which a language
model calls tools. With the package of this repository it designs houses: you talk, the model
calls the operations of Sikkatu, and the house stands beside the conversation. All of it runs
on the tablet; the only thing that goes outside is what you say to the model you chose.

What the package brings:

- **The screen "Sikkatu"** in the side menu: the conversation, and beside it the house as it is
  now. Its plan by storeys, the plot, the variants to choose from, the piles by their load, what
  is wrong with it, what was changed, by whom and why, with a way back, and its files. The next
  step is one button. Touch a room and say what to change in it; touch the side of the plot where
  the road is. Whatever you press is said into the conversation in plain words, so the model does
  it and you see what was asked. On a narrow screen the house covers the conversation; the cross
  puts it away.
- **The house in an answer.** Where the model writes `<sikkatu project="NAME"></sikkatu>` on a
  line of its own, the plan stands there; the variants can be compared and taken right in it.
- **The tools.** Every operation that is open to a model is a tool: `plan.generate` is
  `sikkatu:plan_generate`. Four more belong to the package: `sikkatu:skill` (how a stage of the
  work is done), `sikkatu:job` (how a long operation ended), `sikkatu:upload` (a file of yours:
  a plot from a map in KML, KMZ or GeoJSON, a sketch in DXF, a soil report in PDF) and
  `sikkatu:save` (the finished files into the folder Download).
- **The program itself,** for Linux on ARM64. The package puts it into the Linux of Operit and
  starts its server when it is needed. Nothing is built on the tablet.

The package speaks Russian, English, Chinese, Thai and Spanish, by the language of the tablet.
It is written for Operit 1.12.2.

## Installing

1. Open the terminal of Operit once and wait until its Linux is there.
2. Take the newest build:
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

## Where things are

| what | where |
| --- | --- |
| the houses, a folder each | `/root/.sikkatu/projects/` in the Linux of Operit |
| the program | `/root/.sikkatu/bin/sikkatu` |
| the token of the server | `/root/.sikkatu/token` |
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

The server needs no model of its own here: the one you talk to reads your words.

## When it does not work

| it says | what to do |
| --- | --- |
| the Linux in Operit did not answer | open the terminal of Operit, wait until it is ready, try again |
| there is no program `sikkatu` in the Linux of Operit | only the file `sikkatu.js` was imported, which has no program in it: import `sikkatu.toolpkg` |
| the server did not accept the token | another program answers at this address, or `SIKKATU_TOKEN` is an old one: empty it |
| the port is taken | set another one in `SIKKATU_URL` |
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
- Every call carries an `Idempotency-Key`. When an answer is lost, the package asks for it again
  by that key and the operation is not made twice. When the server was started anew meanwhile
  (`run` of `GET /health` tells), the key says nothing any more, and the model is told so.
- The server is started when nobody answers. Its `/health` has a mark of the tools it offers;
  when that is not the mark of the package, the package ends it, unless a call is at work, and
  starts the program it brought.
- The page is served by the server: `GET /view`, with a key after `#` that opens nothing but
  what is shown (`GET /view/key` gives it to who has the token). The page changes nothing
  itself. What it cannot do in a browser it asks of the program around it, the object
  `SikkatuHost`; the head of `sikkatu-api/src/view/app.js` says what that is, and another
  program can show the page the same way.
- The test `operit_run` runs the scripts in QuickJS, the engine of Operit, with stand-ins for
  what Operit gives them, against the real program.
