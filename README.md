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

SIKKATU's goal is to give **everyone a high-quality house design for free**. A traditional design project takes weeks or months of manual work and costs thousands of dollars. It also carries a big and frequent risk: you run into unqualified people with diplomas who produce faulty designs, and then the house cracks or even collapses. We aim to cut the time by orders of magnitude and the cost to almost nothing, by taking the slow manual routine out of the process and leaving the part that really needs a human: a licensed engineer's review and signature.

> **Status.** The detailed technical specification is complete and kept private. Implementation is in progress. There is nothing to install yet and no release. Watch or star the repository to follow along. Development progress is reported on the [project status page](docs/PROJECT_STATUS.md).

## What it does

You describe the house in plain words (and optionally attach a sketch and a borehole log). SIKKATU does the rest:

1. **Reads the brief** and asks only for what is missing.
2. **Generates floor-plan variants** and applies the one you choose.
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
- **Equipment data comes from manufacturer documents,** not from a model's memory or hard-coded tables. SIKKATU reads the supplied catalogues (for example Midea VRF), stores each value with its page and table, and designs the pipework and selects the units from them.
- **The language model proposes, Rust decides.** The model turns words into structured input and explanations. Geometry, calculations, norm checks and every number in the output are computed and verified by deterministic code. A number without a source is rejected.
- **Independent verification.** A separate crate re-checks the design from the model alone, with more than a hundred machine-readable issue codes. Deliberately broken test houses make sure each check really fires.
- **Fully reproducible.** Every change goes through one dispatcher and is written to a hash-chained journal. Any release can be rebuilt from the model with one command, and the files match bit for bit.
- **Built for agents and for people.** The same operations are available through a CLI, an HTTP API, MCP and a plugin for Operit, and the project directory is plain JSON that a human or another agent can read.
- **Open source under AGPL-3.0-or-later.** The code stays open; houses designed with it can be freely used and sold.

## Safety and responsibility

SIKKATU produces a design package. It does **not** sign or certify anything. Before any construction, the package must be reviewed, corrected where needed and signed by a licensed engineer in your jurisdiction. The software is provided without warranty (see the license).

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
