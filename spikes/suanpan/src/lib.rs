// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-SUANPAN probe: runs suanPan on the reference models of `models/` (and on a few models it
//! writes itself), reads the recorder files and compares them with hand formulas.
//!
//! Units everywhere: N, mm, MPa, t (tonne), s. 1 kN = 1000 N, 1 kN*m = 1e6 N*mm.
//!
//! What suanPan writes, as read from its sources (commit `bf64343`, the same in 4.3):
//! * `plainrecorder T Node|Element TYPE tags...` and `save recorder T` write one text file per
//!   object, `R{T}-{TYPE}{tag}.txt`, Armadillo `raw_ascii` (16 digits): one row per recorded
//!   step, the time first, then the values.
//! * `Node U` and `Node RF` give the six components of the node (U1 U2 U3 UR1 UR2 UR3);
//!   `RF` is the node's resistance (the sum of element forces at the node), so at a loaded
//!   support it is the reaction plus the load applied there.
//! * `Element S` of a B31 gives, for each of its integration points (6 Lobatto points by
//!   default, from node i to node j), the section resistance `[N, M1, M2]`: three numbers per
//!   point, no shear and no torsion. Of a Joint: one force per degree of freedom.
//! * `hdf5recorder T Modal dofs...` writes `R{T}-Modal.h5`, `ModalForce` writes
//!   `R{T}-ModalForce.h5`, `Eigen` writes `Eigenvalue.h5` (fixed name).

pub mod h5;
pub mod hand;
pub mod items;
pub mod models;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// A suanPan installation: a release folder with `suanPan.sh` (4.3), or a folder holding the
/// binary itself with its libraries next to it (the CI build of `third_party/suanpan.rev`).
#[derive(Clone, Debug)]
pub struct Suanpan {
    pub launcher: PathBuf,
    pub label: String,
}

impl Suanpan {
    /// Finds the launcher in `dir`: `suanPan.sh`, then `bin/suanPan`, then `suanPan`.
    pub fn locate(dir: &Path, label: &str) -> Result<Suanpan, String> {
        for cand in ["suanPan.sh", "bin/suanPan", "suanPan"] {
            let p = dir.join(cand);
            if p.is_file() {
                let launcher = p
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", p.display()))?;
                return Ok(Suanpan {
                    launcher,
                    label: label.to_string(),
                });
            }
        }
        Err(format!(
            "no suanPan.sh, bin/suanPan or suanPan in {}",
            dir.display()
        ))
    }
}

/// How a model is started.
#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    /// Command-line flags before `-f model.sp`.
    pub flags: Vec<String>,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
    /// A wrapper in front of the launcher, e.g. `["taskset", "-c", "0"]`.
    pub wrap: Vec<String>,
    /// Lines put at the top of the model (e.g. `set num_threads 1`).
    pub prelude: Vec<String>,
}

impl RunOptions {
    /// `-nu -nc`: no update check, no colour. Printing stays on: `-np` also hides every
    /// warning and error, and the probe reads them from the log.
    pub fn quiet() -> RunOptions {
        RunOptions {
            flags: vec!["-nu".into(), "-nc".into()],
            ..RunOptions::default()
        }
    }

    /// `-nu -nc -np`: the command line `sikkatu-solve` is meant to use.
    pub fn no_print() -> RunOptions {
        RunOptions {
            flags: vec!["-nu".into(), "-nc".into(), "-np".into()],
            ..RunOptions::default()
        }
    }

    /// `-nu -nc`: printing on, for the models whose log is read (`peek eigenvalue`).
    pub fn with_log() -> RunOptions {
        RunOptions {
            flags: vec!["-nu".into(), "-nc".into()],
            ..RunOptions::default()
        }
    }
}

/// One finished run of one model.
#[derive(Clone, Debug)]
pub struct Run {
    pub name: String,
    pub work: PathBuf,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub seconds: f64,
}

impl Run {
    /// The last row of a plain recorder file without its time column.
    pub fn recorder(&self, file: &str) -> Result<Vec<f64>, String> {
        let path = self.work.join(file);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let rows = parse_raw_ascii(&text)?;
        let last = rows
            .last()
            .ok_or_else(|| format!("{}: no rows", path.display()))?;
        if last.is_empty() {
            return Err(format!("{}: empty row", path.display()));
        }
        Ok(last[1..].to_vec())
    }

    /// Names of the recorder files written by the run (`R*.txt`), sorted.
    pub fn recorder_files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.work)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.starts_with('R') && n.ends_with(".txt"))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// The first lines of the log that mention an error or a warning (at most `n`).
    pub fn problems(&self, n: usize) -> Vec<String> {
        self.stdout
            .lines()
            .chain(self.stderr.lines())
            .filter(|l| {
                let l = l.to_ascii_lowercase();
                l.contains("error") || l.contains("warning") || l.contains("fail")
            })
            .take(n)
            .map(|l| l.trim().to_string())
            .collect()
    }
}

/// Runs `model` (the text of a `.sp` file) in a fresh `work_root/name` folder.
pub fn run_model(
    sp: &Suanpan,
    model: &str,
    name: &str,
    work_root: &Path,
    opt: &RunOptions,
) -> Result<Run, String> {
    let work = work_root.join(name);
    if work.exists() {
        std::fs::remove_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    }
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let mut text = String::new();
    for l in &opt.prelude {
        text.push_str(l);
        text.push('\n');
    }
    text.push_str(model);
    std::fs::write(work.join("model.sp"), &text).map_err(|e| e.to_string())?;
    let mut cmd = if opt.wrap.is_empty() {
        Command::new(&sp.launcher)
    } else {
        let mut c = Command::new(&opt.wrap[0]);
        c.args(&opt.wrap[1..]).arg(&sp.launcher);
        c
    };
    cmd.args(&opt.flags)
        .arg("-f")
        .arg("model.sp")
        .current_dir(&work);
    for (k, v) in &opt.env {
        cmd.env(k, v);
    }
    let t0 = Instant::now();
    let out = cmd
        .output()
        .map_err(|e| format!("{}: {e}", sp.launcher.display()))?;
    let seconds = t0.elapsed().as_secs_f64();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let _ = std::fs::write(work.join("stdout.txt"), &stdout);
    let _ = std::fs::write(work.join("stderr.txt"), &stderr);
    Ok(Run {
        name: name.to_string(),
        work,
        code: out.status.code(),
        stdout,
        stderr,
        seconds,
    })
}

/// Parses Armadillo `raw_ascii`: rows of numbers separated by blanks.
pub fn parse_raw_ascii(text: &str) -> Result<Vec<Vec<f64>>, String> {
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row: Result<Vec<f64>, String> = line
            .split_whitespace()
            .map(|t| {
                t.parse::<f64>()
                    .map_err(|e| format!("line {}: {t:?}: {e}", i + 1))
            })
            .collect();
        rows.push(row?);
    }
    Ok(rows)
}

/// The numbers printed under `Eigenvalues:` by `peek eigenvalue` (Armadillo `print`), with the
/// number of significant digits of the shortest one. Blank lines inside the block are skipped:
/// suanPan prints its own messages from another thread, so a blank line can land in it.
pub fn parse_eigen_log(log: &str) -> (Vec<f64>, usize) {
    let mut vals = Vec::new();
    let mut digits = usize::MAX;
    let mut inside = false;
    for line in log.lines() {
        let t = line.trim();
        if t.starts_with("Eigenvalues:") {
            inside = true;
            vals.clear();
            digits = usize::MAX;
            continue;
        }
        if !inside || t.is_empty() {
            continue;
        }
        match t.parse::<f64>() {
            Ok(v) if !t.is_empty() => {
                vals.push(v);
                digits = digits.min(significant_digits(t));
            }
            _ => {
                if !vals.is_empty() {
                    inside = false;
                }
            }
        }
    }
    if vals.is_empty() {
        digits = 0;
    }
    (vals, digits)
}

/// Significant digits of a printed number such as `3.8197e-01` or `0.3820`.
pub fn significant_digits(t: &str) -> usize {
    let mant = t.split(['e', 'E']).next().unwrap_or(t);
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        1
    } else {
        trimmed.len()
    }
}

/// Positions of the default six Lobatto points of a B31 along an element of length `le`,
/// from node i to node j.
pub fn lobatto6(le: f64) -> [f64; 6] {
    let a = ((7.0 + 2.0 * 7f64.sqrt()) / 21.0).sqrt();
    let b = ((7.0 - 2.0 * 7f64.sqrt()) / 21.0).sqrt();
    let xi = [-1.0, -a, -b, b, a, 1.0];
    xi.map(|x| (x + 1.0) / 2.0 * le)
}

/// `[N, M1, M2]` of integration point `k` (0 = node i, 5 = node j) out of a B31 `S` row.
pub fn b31_point(row: &[f64], k: usize) -> Option<[f64; 3]> {
    let s = row.get(3 * k..3 * k + 3)?;
    Some([s[0], s[1], s[2]])
}

/// One comparison with a hand value.
#[derive(Clone, Debug)]
pub struct Check {
    pub item: String,
    pub what: String,
    pub got: Option<f64>,
    pub hand: f64,
    /// Allowed deviation as a fraction of `scale` (or of |hand| when `scale` is 0).
    pub tol: f64,
    pub scale: f64,
    /// Counts for the acceptance; `false` for findings that are only recorded.
    pub acceptance: bool,
    pub note: String,
}

impl Check {
    pub fn new(item: &str, what: &str, got: Option<f64>, hand: f64, tol: f64) -> Check {
        Check {
            item: item.into(),
            what: what.into(),
            got,
            hand,
            tol,
            scale: 0.0,
            acceptance: true,
            note: String::new(),
        }
    }

    pub fn finding(mut self) -> Check {
        self.acceptance = false;
        self
    }

    pub fn scale(mut self, s: f64) -> Check {
        self.scale = s;
        self
    }

    pub fn note(mut self, n: &str) -> Check {
        self.note = n.into();
        self
    }

    /// Relative deviation from the hand value (against `scale` when set).
    pub fn deviation(&self) -> Option<f64> {
        let g = self.got?;
        let base = if self.scale > 0.0 {
            self.scale
        } else {
            self.hand.abs()
        };
        if base == 0.0 {
            return Some(g.abs());
        }
        Some((g - self.hand) / base)
    }

    pub fn pass(&self) -> bool {
        match self.deviation() {
            Some(d) => d.is_finite() && d.abs() <= self.tol,
            None => false,
        }
    }
}

/// Markdown report of one probe run.
#[derive(Default)]
pub struct Report {
    pub text: String,
    pub checks: Vec<Check>,
}

impl Report {
    pub fn line(&mut self, s: &str) {
        self.text.push_str(s);
        self.text.push('\n');
    }

    pub fn add(&mut self, c: Check) {
        self.checks.push(c);
    }

    /// Writes the checks added since index `from` as a table.
    pub fn table_from(&mut self, from: usize) {
        if from >= self.checks.len() {
            return;
        }
        let mut s = String::new();
        s.push_str("| check | suanPan | hand | deviation | allowed | result |\n");
        s.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for c in &self.checks[from..] {
            let got = c.got.map(fmt_num).unwrap_or_else(|| "none".into());
            let dev = c
                .deviation()
                .map(|d| format!("{:+.3}%", d * 100.0))
                .unwrap_or_else(|| "-".into());
            let res = match (c.pass(), c.acceptance) {
                (true, _) => "pass",
                (false, true) => "**FAIL**",
                (false, false) => "differs (finding)",
            };
            let what = if c.note.is_empty() {
                c.what.clone()
            } else {
                format!("{} ({})", c.what, c.note)
            }
            .replace('|', "\\|");
            let _ = writeln!(
                s,
                "| {what} | {got} | {} | {dev} | {:.3}% | {res} |",
                fmt_num(c.hand),
                c.tol * 100.0
            );
        }
        self.text.push_str(&s);
        self.text.push('\n');
    }

    /// Acceptance checks that failed.
    pub fn failures(&self) -> Vec<&Check> {
        self.checks
            .iter()
            .filter(|c| c.acceptance && !c.pass())
            .collect()
    }
}

/// A number for the tables: 6 significant digits, plain when it reads well.
pub fn fmt_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if (1e-3..1e7).contains(&a) {
        let digits = 6 - (a.log10().floor() as i32 + 1);
        let digits = digits.clamp(0, 9) as usize;
        format!("{v:.digits$}")
    } else {
        format!("{v:.5e}")
    }
}

/// Byte comparison of the recorder files of two runs: `None` when they agree, else the first
/// file that differs or is missing.
pub fn compare_recorders(a: &Run, b: &Run) -> Option<String> {
    let fa = a.recorder_files();
    let fb = b.recorder_files();
    if fa.is_empty() {
        return Some("no recorder files".into());
    }
    if fa != fb {
        return Some(format!("file lists differ: {fa:?} / {fb:?}"));
    }
    for f in &fa {
        let x = std::fs::read(a.work.join(f)).ok();
        let y = std::fs::read(b.work.join(f)).ok();
        if x.is_none() || x != y {
            return Some(f.clone());
        }
    }
    None
}
