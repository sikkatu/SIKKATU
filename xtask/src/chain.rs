// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask chain [NAME...] [--project DIR] [--until STEP] [--report DIR] [--update]`
//! (PR 4.6): houses taken the whole way, from the words of the client to what their piles
//! carry, to the bars of all their parts (PR 5.2), to the rafters of their roofs (PR 5.7) and to
//! the schedules of what they take (PR 5.5), with the checks an analysis is held to before it is
//! believed ([`crate::look`]) and with the time and the memory of every step.
//!
//! The houses are those of `second-check` ([`HOUSES`]), an L, three more under a gable, a hip
//! roof and a hip with two slopes, the same three under snow, two of a U with terraces on the
//! roofs of its wings ([`MORE`], PR 5.7), and four houses with walls of layers (PR 4.9). The way
//! begins with the plan: the brief and its first variant, or the sketch, and the report of the
//! ground; the two samples have theirs in `tests/fixtures/`.
//! Then every step is one operation of [`STEPS`], each in a process of its own, as `sikkatu` runs
//! it for a user: so its peak of memory is its own. `--project` takes the directory of any project
//! instead, `--until` stops after a step.
//!
//! A house passes when every step works, the checks of the model find no error, the piles give
//! back what lies on the house (within 0.1 %, and in the same place), the same way once more
//! gives the same files byte for byte, every drawing of its release can be read
//! ([`sikkatu_docs::legible`]), one can build by those of the house itself (`sheet-incomplete`, PR
//! 6.4) and the lists of the roof have all that its joints name, and with every
//! rectangle of its slabs cut into four the numbers stay within [`Finer::LIMITS`]. Its journal,
//! repeated from its first line, gives the same model again (`ops.replay`, PR 5.8). What the
//! columns bring down is shown beside the same loads counted by hand: the check `results`
//! judges that in every house. Then some of the houses go from their frame to their bars once
//! more, with sizes a person has fixed ([`crate::sizes`], PR 5.3).
//!
//! The few numbers of each house stand in `tests/solve/houses.tsv`, the same on every machine;
//! `--update` writes them, never in CI. A change of any step shows there house by house.
//! `--report` leaves `chain.md` with all of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use sikkatu_ops::Reply;

use crate::brief::TempDir;
use crate::look::{Bars, Beside, Finer, Look, Swings};
use crate::second::{HOUSES, UNDER_SNOW};

/// The operations of the way in their order.
pub const STEPS: [&str; 7] = [
    "struct.derive",
    "roof.run",
    "loads.build",
    "solve.run",
    "design.run",
    "export.all",
    "verify.all",
];
/// The houses suanPan does not calculate: an L under a hip roof with a valley, two storeys
/// under a gable, one under a hip roof, one under a hip that is gentler along its edges, and
/// the last three under the snow of the fourth region, which lies in three ways and in five;
/// then two on pile caps and one on a raft whose walls are made of layers with a facing of
/// bricks, and the L with solar panels on its walls; then the houses of a U under snow: with
/// gullies in its terraces, and with a facing of bricks up to the caps of their parapets.
pub const MORE: [&str; 13] = [
    "b08",
    "b09",
    "b11",
    "b12",
    "b09-snow",
    "b11-snow",
    "b12-snow",
    "house-a-walls",
    "house-b-walls",
    "b09-walls",
    "b08-solar",
    "b32-snow",
    "b32-walls",
];
/// The first step, before the operations: the plan of the house and the report of the ground.
const PLAN: &str = "plan";
/// After them: the journal of the house once more from its first line.
const REPLAY: &str = "ops.replay";
/// The last one: the same house with fixed sizes.
const SIZES: &str = "sizes";
/// The numbers of the houses.
pub const KEPT: &str = "tests/solve/houses.tsv";
const HEAD: [&str; 39] = [
    "house",
    "run",
    "drawn",
    "weight_t",
    "piles",
    "pile_pct",
    "settles_mm",
    "slab_mm",
    "beam_mm",
    "sways_s",
    "modes",
    "columns_by_hand",
    "groups_by_hand",
    "finer_pct",
    "bars",
    "steel_kg",
    "slabs_kg",
    "caps_kg",
    "tied_h",
    "diameters_mm",
    "nets",
    "caps",
    "piles_off_mm",
    "column_kinds",
    "used",
    "forgives",
    "every_bar",
    "positions",
    "laps",
    "left_pct",
    "rafters",
    "rafters_kg",
    "rafters_used",
    "rafters_sheets",
    "concrete_m3",
    "order_m3",
    "forms_m2",
    "schedules",
    "sheets",
];

/// The time and the memory a step took.
#[derive(Clone, Debug, PartialEq)]
pub struct Took {
    pub step: String,
    pub seconds: f64,
    pub mib: f64,
}

/// A house that has gone its way.
#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub name: String,
    pub took: Vec<Took>,
    /// What does not hold, in words; empty for a house that passes.
    pub wrong: Vec<String>,
    /// What was seen after the last step; none when the way ended before it.
    pub look: Option<Look>,
}

/// One house to take.
#[derive(Clone, Debug, PartialEq)]
struct House {
    name: String,
    /// The directory of its project, when it is none of [`houses`].
    from: Option<PathBuf>,
}

/// The names of the houses that go the way when none is asked for.
pub(crate) fn houses() -> Vec<&'static str> {
    HOUSES.into_iter().chain(MORE).collect()
}

/// Runs this program for a part of the way. Its words go to `reply`.
fn child(exe: &Path, args: &[&str], reply: &Path) -> Result<(i32, Took), String> {
    let out = fs::File::create(reply).map_err(|e| format!("{}: {e}", reply.display()))?;
    let mut c = Command::new(exe);
    c.arg("chain").args(args);
    c.stdin(Stdio::null()).stdout(out);
    let (code, seconds, mib) = crate::tablet::measured(c, &args.join(" "));
    let took = Took {
        step: args[1].to_string(),
        seconds,
        mib,
    };
    Ok((code, took))
}

/// The words of a child that failed, no more than a screen of them.
fn words(reply: &Path) -> String {
    let text = fs::read_to_string(reply).unwrap_or_default();
    text.chars().take(2000).collect()
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or(format!("{}: not UTF-8", path.display()))
}

/// A directory with all that is in it.
pub(crate) fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        match e.file_type()?.is_dir() {
            true => copy(&e.path(), &to.join(e.file_name()))?,
            false => drop(fs::copy(e.path(), to.join(e.file_name()))?),
        }
    }
    Ok(())
}

/// Takes a house its way with `exe`, this very program, twice, and looks at it.
fn go(exe: &Path, dir: &Path, house: &House, until: &str) -> Result<Gone, String> {
    let mut gone = Gone {
        name: house.name.clone(),
        took: Vec::new(),
        wrong: Vec::new(),
        look: None,
    };
    let reply = dir.join(format!("{}.reply.json", house.name));
    let from = house.from.as_deref().map_or(Ok(""), text)?;
    let args = ["--plan", &house.name, "--in", text(dir)?, "--from", from];
    let (code, took) = child(exe, &args, &reply)?;
    gone.took.push(Took {
        step: PLAN.to_string(),
        ..took
    });
    if code != 0 {
        gone.wrong.push(format!("the plan: {}", words(&reply)));
        return Ok(gone);
    }
    let (first, second) = (dir.join(&house.name), dir.join("again").join(&house.name));
    copy(&first, &second).map_err(|e| format!("{}: {e}", second.display()))?;
    let last = STEPS.iter().position(|s| *s == until);
    let steps = &STEPS[..=last.unwrap_or(STEPS.len() - 1)];
    for (n, project) in [&first, &second].into_iter().enumerate() {
        for step in steps {
            let args = ["--step", step, "--in", text(project)?];
            let (code, took) = child(exe, &args, &reply)?;
            if code == SKIPPED {
                continue;
            }
            if n == 0 {
                gone.took.push(took);
            }
            if code != 0 {
                gone.wrong.push(format!("{step}: {}", words(&reply)));
                return Ok(gone);
            }
            if n == 0 && *step == "export.all" {
                gone.wrong.extend(unread(project)?);
            }
        }
    }
    if steps.len() == STEPS.len() {
        let args = ["--look", text(&first)?, "--in", text(&second)?];
        let (code, _) = child(exe, &args, &reply)?;
        let said = fs::read_to_string(&reply).unwrap_or_default();
        match serde_json::from_str::<Look>(&said) {
            Ok(look) if code == 0 => {
                gone.wrong.extend(faults(&look));
                gone.look = Some(look);
            }
            _ => gone.wrong.push(format!("the look: {}", words(&reply))),
        }
        let args = ["--step", REPLAY, "--in", text(&first)?];
        let (code, took) = child(exe, &args, &reply)?;
        if code != SKIPPED {
            gone.took.push(took);
            if code != 0 {
                gone.wrong.push(format!("{REPLAY}: {}", words(&reply)));
            }
        }
        if house.from.is_none() && gone.wrong.is_empty() {
            let args = ["--sizes", &house.name, "--in", text(&first)?];
            let (code, took) = child(exe, &args, &reply)?;
            if code == SKIPPED {
                return Ok(gone);
            }
            gone.took.push(Took {
                step: SIZES.to_string(),
                ..took
            });
            match code {
                0 => print!("{}", words(&reply)),
                _ => gone.wrong.push(format!("fixed sizes: {}", words(&reply))),
            }
        }
    }
    Ok(gone)
}

/// What keeps the drawings of a release from being read, and what those of its joints name that
/// is on no list; a house may have none yet.
fn unread(project: &Path) -> Result<Vec<String>, String> {
    let dir = project.join("out/drawings");
    let Ok(all) = fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<PathBuf> = all.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.sort();
    let mut out = Vec::new();
    let mut sheets = Vec::new();
    for file in files {
        let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let mut faults = sikkatu_docs::legible::faults(&bytes);
        // On a plan no line goes through a word; over a crowded roof a few may.
        if name.starts_with("A-") {
            faults.extend(sikkatu_docs::legible::struck(&bytes));
        } else {
            sheets.push((name.to_string(), bytes));
        }
        out.extend(faults.into_iter().map(|f| format!("{name}: {f}")));
    }
    out.extend(sikkatu_docs::rafters::unlisted(&sheets));
    Ok(out)
}

/// What does not hold in a house.
pub fn faults(l: &Look) -> Vec<String> {
    let mut out = Vec::new();
    if l.balance_pct > 100.0 * sikkatu_verify::results::BALANCE {
        out.push(format!(
            "the piles give back {:.2} % more or less than lies on the house",
            l.balance_pct
        ));
    }
    if l.apart_mm > sikkatu_verify::results::MIDDLE_MM {
        out.push(format!("the piles answer {} mm off the loads", l.apart_mm));
    }
    if !l.unlike.is_empty() {
        out.push(format!("once more, other bytes: {}", l.unlike.join(", ")));
    }
    let kinds = ["piles", "bending", "shear", "slabs", "periods"];
    let limits = Finer::LIMITS.all();
    for ((kind, pct), limit) in kinds.into_iter().zip(l.finer.all()).zip(limits) {
        if pct > limit {
            out.push(format!(
                "on a finer mesh {kind} go {pct:.1} % away, {limit} % is the limit"
            ));
        }
    }
    out
}

/// The exit code of a step with nothing to do.
pub(crate) const SKIPPED: i32 = 3;

/// The parts of the way, each in a process of its own: `--plan NAME --in DIR --from PROJECT`,
/// `--step OPERATION --in PROJECT`, `--look PROJECT --in THE-SAME-ONCE-MORE`, `--sizes NAME --in
/// PROJECT`. `None` when the words are for the whole command.
fn part(args: &[String]) -> Option<Result<i32, String>> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match words[..] {
        ["--plan", name, "--in", dir, "--from", from] => {
            let (root, dir) = (crate::workspace_root(), Path::new(dir));
            match from {
                "" => crate::second::planned(&root, dir, name).map(drop),
                from => crate::second::sample(Path::new(from), &dir.join(name)),
            }
            .map(|()| 0)
        }
        ["--step", op, "--in", project] => step(op, Path::new(project)),
        ["--sizes", name, "--in", project] => crate::sizes::run(name, Path::new(project)),
        ["--look", project, "--in", again] => {
            crate::look::look(Path::new(project), Path::new(again)).and_then(|l| {
                println!("{}", serde_json::to_string(&l).map_err(|e| e.to_string())?);
                Ok(0)
            })
        }
        _ => return None,
    };
    Some(done)
}

/// The model of a project as it is written.
pub(crate) fn model_of(project: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(project.join("project.json"));
    serde_json::from_str(&text.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Whether a house has a roof rafters are worked out for: one that is not flat.
pub(crate) fn one_pitched_roof(model: &Value) -> bool {
    let roofs = model["arch"]["roofs"].as_array().into_iter().flatten();
    roofs.filter(|r| r["kind"] != "flat").count() == 1
}

/// Repeats the journal of a project from its first line; that of a sample begins with a model
/// somebody has put there, and there is nothing to repeat.
fn replayed(project: &Path) -> Result<i32, String> {
    let r = crate::second::call(REPLAY, json!({}), project, None);
    println!("{}", r.to_json());
    let stopped = r.result.map(|v| v["stopped"].clone());
    Ok(match stopped {
        Some(at) if at["seq"] == 1 => SKIPPED,
        Some(at) if at.is_null() => 0,
        _ => 1,
    })
}

fn step(op: &str, project: &Path) -> Result<i32, String> {
    if op == REPLAY {
        return replayed(project);
    }
    let args = match op {
        "struct.derive" => {
            // A sample may have its frame already.
            let model = model_of(project)?;
            let framed = model["struct"]["columns"].as_array();
            if framed.is_some_and(|c| !c.is_empty()) {
                return Ok(SKIPPED);
            }
            json!({"country": "th"})
        }
        "roof.run" => {
            // Where it snows they are of timber if that holds the roof.
            if !one_pitched_roof(&model_of(project)?) {
                return Ok(SKIPPED);
            }
            let name = project.file_name().and_then(|n| n.to_str());
            match name.is_some_and(|n| n.ends_with(UNDER_SNOW)) {
                true => json!({"material": "timber"}),
                false => json!({}),
            }
        }
        _ => json!({}),
    };
    let timber = args["material"] == "timber";
    let mut r = crate::second::call(op, args, project, None);
    let says = |r: &Reply, why: &str| !r.ok && r.to_json().contains(&format!("\"{why}\""));
    if timber && says(&r, "roof-too-weak") {
        r = crate::second::call(op, json!({}), project, None);
    }
    println!("{}", r.to_json());
    // Over an L there are no rafters yet: the roof rests on the beams all the same.
    if op == "roof.run" && says(&r, "roof-shape") {
        return Ok(SKIPPED);
    }
    // An error in the model is an answer of verify.all, not a fault of the call.
    let errors = r.result.as_ref().map_or(0, |v| match op {
        "verify.all" => errors(v),
        _ => 0,
    });
    Ok(i32::from(!r.ok || errors > 0))
}

/// The errors in the answer of `verify.all`; a sheet one cannot build by is one of ours.
fn errors(report: &Value) -> usize {
    let issues = report["issues"].as_array().into_iter().flatten();
    issues
        .filter(|i| i["severity"] == "error" || i["code"] == "sheet-incomplete")
        .count()
}

fn pair(v: &Option<[f64; 2]>) -> String {
    v.map_or("-".to_string(), |[a, b]| format!("{a}/{b}"))
}

/// The periods of a house, with a word when it turns first.
fn sways(s: &Swings) -> String {
    let all = s.periods_s.map(|v| format!("{v:.2}")).join(" ");
    let turns = if s.twists_first { " turns" } else { "" };
    all + turns
}

fn diameters(b: &Bars, by: &str) -> String {
    let all: Vec<String> = b.diameters_mm.iter().map(i64::to_string).collect();
    all.join(by)
}

/// The numbers of a house that stay the same on every machine, by the columns of [`HEAD`].
pub fn row(name: &str, l: &Look) -> String {
    let by_hand = |b: &Beside| format!("{:.2}..{:.2}", b.least.1, b.most.1);
    let finer = l.finer.all().map(|v| format!("{v:.1}")).join(" ");
    let b = &l.bars;
    let r = l.rafters.as_ref();
    let or_none = |v: Option<String>| v.unwrap_or("-".to_string());
    let [x, y] = l.swings.moved_pct;
    [
        name.to_string(),
        l.run.clone(),
        l.drawn.clone(),
        l.weight_t.to_string(),
        l.piles.to_string(),
        l.pile_pct.map_or("-".to_string(), |v| v.to_string()),
        format!("{}..{}", l.settles_mm[0], l.settles_mm[1]),
        pair(&l.slab_mm),
        pair(&l.beam_mm),
        sways(&l.swings),
        format!("{} {x:.1} {y:.1}", l.swings.modes),
        by_hand(&l.columns),
        by_hand(&l.groups),
        finer,
        b.run.clone(),
        b.kg.to_string(),
        b.slabs_kg.to_string(),
        b.caps_kg.to_string(),
        b.hours.to_string(),
        diameters(b, " "),
        b.nets.clone(),
        b.caps.clone(),
        b.off_mm.map_or("-".to_string(), |v| v.to_string()),
        b.kinds.to_string(),
        b.used.to_string(),
        b.forgives.to_string(),
        b.every.to_string(),
        b.positions.to_string(),
        b.laps.to_string(),
        b.left_pct.to_string(),
        or_none(r.map(|r| r.run.clone())),
        or_none(r.map(|r| r.kg.to_string())),
        or_none(r.map(|r| r.used.to_string())),
        or_none(r.map(|r| format!("{} {}", r.sheets, r.drawn))),
        l.takes.concrete_m3.to_string(),
        l.takes.order_m3.to_string(),
        l.takes.forms_m2.to_string(),
        format!("{} {}", l.takes.schedules, l.takes.written),
        format!("{} {}", l.sheets.sheets, l.sheets.drawn),
    ]
    .join("\t")
}

/// `tests/solve/houses.tsv` of these houses.
pub fn kept(gone: &[Gone]) -> String {
    let mut out = HEAD.join("\t") + "\n";
    for g in gone {
        if let Some(l) = &g.look {
            out.push_str(&row(&g.name, l));
            out.push('\n');
        }
    }
    out
}

/// The names of the houses whose row is not the one in `text`.
pub fn other_than(text: &str, gone: &[Gone]) -> Vec<String> {
    let rows: Vec<&str> = text.lines().skip(1).collect();
    let known = |g: &&Gone| houses().contains(&g.name.as_str());
    let same = |g: &Gone| {
        g.look
            .as_ref()
            .is_none_or(|l| rows.contains(&row(&g.name, l).as_str()))
    };
    let others = gone.iter().filter(known).filter(|g| !same(g));
    others.map(|g| g.name.clone()).collect()
}

/// `chain.md`: what was seen of each house, and the time and the memory of its steps.
pub fn page(gone: &[Gone]) -> String {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut out = format!(
        "# Houses from the words of the client to what their piles carry\n\n\
         On {}, {cores} processors.\n\n\
         By hand: what the analysis gives the columns, and the groups of piles, for one ton by the \
         lever, the least and the largest. Finer: how far the largest numbers go when every \
         rectangle of the slabs is cut into four, %.\n\n\
         | house | weight, t | piles | the pile nearest to its limit, % | they settle, mm | \
         unknowns | columns by hand | groups of piles by hand | finer: piles | bending | shear | \
         slabs | periods | it |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        std::env::consts::ARCH
    );
    let by_hand = |b: &Beside| {
        let of = |v: &(String, f64)| format!("{:.2} ({})", v.1, v.0);
        format!("{} .. {}", of(&b.least), of(&b.most))
    };
    for g in gone {
        let it = match g.wrong.is_empty() {
            true => "passes".to_string(),
            false => format!("**{}**", g.wrong.join("; ").replace(['\n', '|'], " ")),
        };
        let cells = match &g.look {
            Some(l) => [
                l.weight_t.to_string(),
                l.piles.to_string(),
                l.pile_pct.map_or("-".to_string(), |v| v.to_string()),
                format!("{}..{}", l.settles_mm[0], l.settles_mm[1]),
                l.unknowns.to_string(),
                by_hand(&l.columns),
                by_hand(&l.groups),
                l.finer.all().map(|v| format!("{v:.2}")).join(" | "),
            ]
            .join(" | "),
            None => ["-"; 12].join(" | "),
        };
        out.push_str(&format!("| {} | {cells} | {it} |\n", g.name));
    }
    out.push_str(
        "\n## Sways\n\nPushed once, how long the frame of the house takes to go to and fro along X, \
         along Y and round its middle; how many modes were taken, and what part of the house they \
         move. The walls hold a real house as well: it is several times faster.\n\n\
         | house | along X, s | along Y, s | round, s | turns first | modes | move along X, % | \
         along Y, % |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for g in gone {
        let cells = g.look.as_ref().map_or(["-"; 7].join(" | "), |l| {
            let s = &l.swings;
            let turns = if s.twists_first { "yes" } else { "no" };
            let periods = s.periods_s.map(|v| format!("{v:.2}")).join(" | ");
            let moved = s.moved_pct.map(|v| format!("{v:.1}")).join(" | ");
            format!("{periods} | {turns} | {} | {moved}", s.modes)
        });
        out.push_str(&format!("| {} | {cells} |\n", g.name));
    }
    out.push_str(
        "\n## Bars\n\nThe steel of the house, and of it in the slabs, the raft, the stairs and the \
         floor on the ground, and in the caps of the piles; the nets of the slabs: a diameter every \
         so many mm, and in how many places one more bar goes between every two; the caps: on how \
         many piles, the bars along the longer side and across it, their diameter; how far from \
         its place any pile may stand; how much of the strength the part most used uses; how many \
         times all the loads the weakest part still carries after the worst mistake on the \
         site; how many bars there are of how many positions, how many of them go on in place of \
         another, and how much of what is bought is left over.\n\n\
         | house | steel, kg | in slabs | in caps | hours to tie it | diameters, mm | nets | caps \
         | a pile aside, mm | kinds of columns | used | forgives | bars | positions | laps | left \
         over, % |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- \
         | --- |\n",
    );
    for g in gone {
        let cells = g.look.as_ref().map_or(["-"; 15].join(" | "), |l| {
            let b = &l.bars;
            [
                b.kg.to_string(),
                b.slabs_kg.to_string(),
                b.caps_kg.to_string(),
                b.hours.to_string(),
                diameters(b, ", "),
                b.nets.clone(),
                b.caps.clone(),
                b.off_mm.map_or("-".to_string(), |v| v.to_string()),
                b.kinds.to_string(),
                b.used.to_string(),
                b.forgives.to_string(),
                b.every.to_string(),
                b.positions.to_string(),
                b.laps.to_string(),
                b.left_pct.to_string(),
            ]
            .join(" | ")
        });
        out.push_str(&format!("| {} | {cells} |\n", g.name));
    }
    out.push_str(
        "\n## Rafters\n\nWhat they are of and how far apart, what the whole frame of the roof \
         weighs with its battens, how many pieces it is cut of, how much of its strength the \
         member or the joint most used needs.\n\n\
         | house | of | apart, mm | kg | pieces | used |\n\
         | --- | --- | --- | --- | --- | --- |\n",
    );
    for g in gone {
        let r = g.look.as_ref().and_then(|l| l.rafters.as_ref());
        let cells = r.map_or(["-"; 5].join(" | "), |r| {
            [
                r.material.clone(),
                r.spacing_mm.to_string(),
                r.kg.to_string(),
                r.pieces.to_string(),
                r.used.to_string(),
            ]
            .join(" | ")
        });
        out.push_str(&format!("| {} | {cells} |\n", g.name));
    }
    out.push_str(
        "\n## What a house takes\n\nThe concrete of its frame, each place of it once, and how much \
         of it to order; the shuttering; how many files of schedules its release has.\n\n\
         | house | concrete, m3 | to order, m3 | by a tonne of steel, m3 | shuttering, m2 | files |\n\
         | --- | --- | --- | --- | --- | --- |\n",
    );
    for g in gone {
        let cells = g.look.as_ref().map_or(["-"; 5].join(" | "), |l| {
            let t = &l.takes;
            [
                t.concrete_m3.to_string(),
                t.order_m3.to_string(),
                format!("{:.1}", t.concrete_m3 / (l.bars.kg / 1000.0).max(1e-9)),
                t.forms_m2.to_string(),
                t.schedules.to_string(),
            ]
            .join(" | ")
        });
        out.push_str(&format!("| {} | {cells} |\n", g.name));
    }
    let last = [REPLAY, SIZES];
    let steps: Vec<&str> = [PLAN].into_iter().chain(STEPS).chain(last).collect();
    for (what, of, digits) in [
        ("Seconds", (|t: &Took| t.seconds) as fn(&Took) -> f64, 2),
        ("Peak of memory, MiB", |t: &Took| t.mib, 0),
    ] {
        out.push_str(&format!(
            "\n## {what}\n\n| house | {} |\n|{}\n",
            steps.join(" | "),
            " --- |".repeat(steps.len() + 1)
        ));
        for g in gone {
            let cell = |step: &&str| {
                let took = g.took.iter().find(|t| t.step == *step);
                took.map_or("-".to_string(), |t| format!("{:.digits$}", of(t)))
            };
            let cells: Vec<String> = steps.iter().map(cell).collect();
            out.push_str(&format!("| {} | {} |\n", g.name, cells.join(" | ")));
        }
    }
    out
}

struct Asked {
    houses: Vec<House>,
    until: String,
    report: Option<PathBuf>,
    update: bool,
}

fn asked(args: &[String]) -> Result<Asked, String> {
    let known = |name: &str| House {
        name: name.to_string(),
        from: None,
    };
    let mut a = Asked {
        houses: Vec::new(),
        until: STEPS[STEPS.len() - 1].to_string(),
        report: None,
        update: false,
    };
    let mut it = args.iter();
    while let Some(w) = it.next() {
        let mut value = || it.next().ok_or(format!("{w}: a value is missing"));
        match w.as_str() {
            "--project" => {
                let from = PathBuf::from(value()?);
                if !from.join("project.json").is_file() {
                    return Err(format!("{}: no project.json there", from.display()));
                }
                let name = from.file_name().and_then(|n| n.to_str());
                let name = name.ok_or(format!("{}: no name", from.display()))?;
                a.houses.push(House {
                    name: name.to_string(),
                    from: Some(from.canonicalize().map_err(|e| e.to_string())?),
                });
            }
            "--until" => {
                a.until = value()?.clone();
                if !STEPS.contains(&a.until.as_str()) {
                    return Err(format!("{}: not one of {}", a.until, STEPS.join(", ")));
                }
            }
            "--report" => a.report = Some(PathBuf::from(value()?)),
            "--update" => a.update = true,
            name if houses().contains(&name) => a.houses.push(known(name)),
            other => return Err(format!("{other}: not one of {}", houses().join(", "))),
        }
    }
    if a.houses.is_empty() {
        a.houses = houses().into_iter().map(known).collect();
    }
    if a.update && std::env::var_os("CI").is_some() {
        return Err("--update does not run in CI".to_string());
    }
    if a.update && (a.houses.len() != houses().len() || a.until != STEPS[STEPS.len() - 1]) {
        return Err("--update takes every house the whole way".to_string());
    }
    Ok(a)
}

/// Takes the houses their way with `exe`, this program.
fn all(exe: &Path, a: &Asked) -> Result<Vec<Gone>, String> {
    let work = TempDir::new("chain")?;
    let mut out = Vec::new();
    for house in &a.houses {
        let g = go(exe, work.path(), house, &a.until)?;
        let seconds: f64 = g.took.iter().map(|t| t.seconds).sum();
        match g.wrong.is_empty() {
            true => println!("{}: {seconds:.1} s", g.name),
            false => eprintln!("chain: {}: {}", g.name, g.wrong.join("\n  ")),
        }
        out.push(g);
        // The projects of a house are large, and nobody asks for them again.
        for dir in [work.path().join(&house.name), work.path().join("again")] {
            let _ = fs::remove_dir_all(dir);
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    if let Some(done) = part(args) {
        return done.unwrap_or_else(|e| {
            println!("{e}");
            1
        });
    }
    let done = asked(args).map_err(|e| (e, 2)).and_then(|a| {
        let exe = std::env::current_exe().map_err(|e| (e.to_string(), 1))?;
        command(&exe, &a).map_err(|e| (e, 1))
    });
    done.unwrap_or_else(|(e, code)| {
        eprintln!("chain: {e}");
        code
    })
}

fn command(exe: &Path, a: &Asked) -> Result<i32, String> {
    let gone = all(exe, a)?;
    let page = page(&gone);
    println!("\n{page}");
    if let Some(dir) = &a.report {
        fs::create_dir_all(dir)
            .and_then(|()| fs::write(dir.join("chain.md"), &page))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let good = gone.iter().all(|g| g.wrong.is_empty());
    let file = crate::workspace_root().join(KEPT);
    if a.update {
        if !good {
            return Err(format!("{KEPT} stays as it was: not every house passes"));
        }
        fs::write(&file, kept(&gone)).map_err(|e| format!("{KEPT}: {e}"))?;
        println!("chain: wrote {KEPT}");
        return Ok(0);
    }
    let others = other_than(&fs::read_to_string(&file).unwrap_or_default(), &gone);
    if !others.is_empty() {
        eprintln!("chain: other numbers than in {KEPT}: {}", others.join(", "));
        for g in gone.iter().filter(|g| others.contains(&g.name)) {
            eprintln!(
                "  {}",
                g.look.as_ref().map_or(String::new(), |l| row(&g.name, l))
            );
        }
    }
    let passed = good && others.is_empty();
    println!(
        "chain: {}",
        match passed {
            true => "every house passes",
            false => "not every house passes, see above",
        }
    );
    Ok(i32::from(!passed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{Rafters, Sheets, Takes};

    fn look() -> Look {
        Look {
            run: "solve-1".into(),
            drawn: "abc".into(),
            weight_t: 141.8,
            piles: 29,
            unknowns: 7296,
            pile_pct: Some(78.0),
            settles_mm: [5.1, 7.8],
            slab_mm: None,
            beam_mm: Some([2.0, 22.0]),
            swings: Swings {
                periods_s: [0.643, 0.675, 0.54],
                twists_first: true,
                modes: 24,
                moved_pct: [95.31, 97.0],
            },
            balance_pct: 0.0,
            apart_mm: 0.0,
            columns: Beside {
                least: ("col-5".into(), 0.93),
                most: ("col-9".into(), 1.1),
            },
            groups: Beside::default(),
            bars: Bars {
                run: "design-1".into(),
                kg: 3153.0,
                slabs_kg: 1268.0,
                caps_kg: 224.0,
                hours: 82.0,
                diameters_mm: vec![12, 16],
                nets: "10@200+2".into(),
                caps: "2:3x7d10".into(),
                off_mm: Some(70),
                kinds: 3,
                used: 0.97,
                forgives: 1.22,
                every: 2027,
                positions: 23,
                laps: 24,
                left_pct: 3.6,
            },
            rafters: Some(Rafters {
                run: "roof-1".into(),
                material: "timber".into(),
                spacing_mm: 600,
                kg: 1627.0,
                pieces: 101,
                used: 0.913,
                sheets: 14,
                drawn: "def".into(),
            }),
            takes: Takes {
                concrete_m3: 39.87,
                order_m3: 43.5,
                forms_m2: 300.52,
                schedules: 19,
                written: "ghi".into(),
            },
            sheets: Sheets {
                sheets: 9,
                drawn: "jkl".into(),
            },
            unlike: Vec::new(),
            finer: Finer {
                piles: 0.02,
                bends: 2.4,
                shear: 4.2,
                slabs: 2.7,
                sways: 0.13,
            },
        }
    }

    #[test]
    fn a_fault_is_named() {
        assert_eq!(faults(&look()), Vec::<String>::new());
        let mut l = look();
        l.balance_pct = 0.2;
        l.apart_mm = 12.0;
        l.unlike = vec!["out/model.ifc".into()];
        l.finer.shear = 9.0;
        let found = faults(&l);
        assert_eq!(found.len(), 4, "{found:?}");
        for (words, want) in
            found
                .iter()
                .zip(["0.20 %", "12 mm", "out/model.ifc", "shear go 9.0 %"])
        {
            assert!(words.contains(want), "{words}");
        }
    }

    #[test]
    fn a_house_with_other_numbers_is_named() {
        let gone = |name: &str| Gone {
            name: name.into(),
            took: Vec::new(),
            wrong: Vec::new(),
            look: Some(look()),
        };
        let houses = [gone("house-a"), gone("mine")];
        let text = kept(&houses);
        let row = "house-a\tsolve-1\tabc\t141.8\t29\t78\t5.1..7.8\t-\t2/22\t0.64 0.68 0.54 turns\t24 95.3 97.0\t0.93..1.10\t0.00..0.00\t0.0 2.4 4.2 2.7 0.1\tdesign-1\t3153\t1268\t224\t82\t12 16\t10@200+2\t2:3x7d10\t70\t3\t0.97\t1.22\t2027\t23\t24\t3.6\troof-1\t1627\t0.913\t14 def\t39.87\t43.5\t300.52\t19 ghi\t9 jkl";
        assert_eq!(text.lines().nth(1), Some(row));
        assert_eq!(text.lines().next().unwrap().split('\t').count(), HEAD.len());
        assert_eq!(other_than(&text, &houses), Vec::<String>::new());
        // A project of someone's own has no numbers to be held to.
        assert_eq!(other_than("", &houses), ["house-a"]);
    }
}
