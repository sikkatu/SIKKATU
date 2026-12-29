// SPDX-License-Identifier: AGPL-3.0-or-later
//! A scheme as a model of suanPan, another program for the analysis of structures
//! (<https://github.com/TLCFEM/suanPan>), and what it gives beside the analysis of this crate:
//! one house calculated by two programs that share nothing but the scheme (PR 4.5).
//!
//! What stands for what is told and tried in `spikes/suanpan/RESULT.md` (items 9 and 10, the
//! decisions):
//!
//! * a bar is an `EB31OS`, a beam with true torsion; its warping is left free;
//! * a plate is an `SGCMS`, a thin plate as the one of [`crate::plate`] and made in another way.
//!   `S4`, which the probe took for slabs on beams, is not good for a raft: it has shapes that
//!   cost nothing, and a pile under a corner of it wakes them (the piles of `house-b` come out
//!   7 % apart, and 51 % on a mesh twice as fine);
//! * the point that a spring holds is a node of its own at the end of a stiff `B31`; the
//!   spring is a `Joint` between it and a node that stands still;
//! * the loads come to the nodes as forces by the lever, without the moments that [`crate::bar`]
//!   and [`crate::plate`] give the joints: a mistake in those would show;
//! * all the cases act at once and without factors: the equations of the scheme are the same for
//!   every case, so one list of loads tries them all;
//! * the forms in which a house sways by itself are tried by statics too (PR 6.1): what pushes the
//!   masses in a form must move the house just so, and moves it otherwise where the form or its
//!   frequency is wrong. suanPan has a step that looks for frequencies (`step frequency`). It
//!   keeps a square of numbers as wide as all the unknowns for them, two to six gigabytes for a
//!   house of two storeys, and prints five digits; here the model of the loads will do.
//!
//! suanPan writes a file for each object it is asked about. So only some are: every pile, the
//! ends of every beam and column and the place where it bends the most, and of each slab the
//! places where it bends and goes down the most.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use sikkatu_model::results::{Compared, What};
use sikkatu_model::Real;

use crate::scheme::{cross, dot, minus, Put, Scheme, Spring, V3};

/// How far apart the two calculations may be, as a share of the largest number of the kind in
/// the house: more than two kinds of finite elements make. Over 43 houses they make 0.08 % for
/// piles, 0.25 % for how far things go down, 0.12 % for the forces along bars, 1.1 % for what
/// bends them and 8 % for slabs, near whose supports the moments change the fastest. How far 42
/// houses go sideways was worked out by the formulas of suanPan's elements: 1.3 % apart on a raft,
/// into which the columns press where it is cut, 0.12 % on pile caps.
pub const APART_FORCE: f64 = 0.01;
pub const APART_BEND: f64 = 0.05;
pub const APART_SLAB: f64 = 0.15;
pub const APART_SWAY: f64 = 0.03;
/// And what is never worth a word, whatever its share: kN, kN·m, kN·m per metre; mm.
pub const NOTHING: f64 = 0.5;
pub const NOTHING_MM: f64 = 0.1;

/// How far apart numbers of a kind may be when the largest of them is `largest`.
pub fn allowed(what: What, largest: f64) -> f64 {
    let (share, least) = match what {
        What::Pile | What::Axial => (APART_FORCE, NOTHING),
        What::Down => (APART_FORCE, NOTHING_MM),
        What::Bend => (APART_BEND, NOTHING),
        What::Slab => (APART_SLAB, NOTHING),
        What::Sway => (APART_SWAY, NOTHING_MM),
    };
    (share * largest).max(least)
}

/// A place both programs are asked about.
#[derive(Clone, Debug)]
pub struct Asked {
    pub what: What,
    /// The part of the house.
    pub id: String,
    pub ours: f64,
    /// The file of suanPan with the answer, how many numbers it has, and how much of each makes
    /// the number asked for.
    pub file: String,
    pub width: usize,
    pub of: Vec<(usize, f64)>,
}

/// A place with both of its numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub what: What,
    pub id: String,
    pub ours: f64,
    pub theirs: f64,
}

/// A model and the places that are asked about.
#[derive(Clone, Debug, Default)]
pub struct Deck {
    pub text: String,
    pub asked: Vec<Asked>,
}

/// Why an answer cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoAnswer {
    pub file: String,
}

impl NoAnswer {
    fn of(file: &str) -> NoAnswer {
        NoAnswer {
            file: file.to_string(),
        }
    }
}

impl Deck {
    /// The model of `scheme` with a file for each of the places.
    pub fn new(scheme: &Scheme, asked: Vec<Asked>) -> Deck {
        Deck::called(HEAD, scheme, asked)
    }

    /// The same of a scheme pushed in its forms of vibration.
    pub fn pushed(scheme: &Scheme, asked: Vec<Asked>) -> Deck {
        Deck::called(PUSHED, scheme, asked)
    }

    fn called(head: &str, scheme: &Scheme, asked: Vec<Asked>) -> Deck {
        let mut files: BTreeSet<&str> = asked.iter().map(|a| a.file.as_str()).collect();
        let mut of = |count: usize, name: &dyn Fn(usize) -> String| -> Vec<usize> {
            (0..count)
                .filter(|i| files.remove(name(*i).as_str()))
                .collect()
        };
        let objects = Objects {
            joints: of(scheme.joints.len() + scheme.springs.len(), &node_file),
            bars: of(scheme.bars.len(), &bar_file),
            plates: of(scheme.plates.len(), &|i| plate_file(scheme, i)),
        };
        Deck {
            text: called(head, scheme, &objects),
            asked,
        }
    }

    /// The files suanPan is to write.
    pub fn files(&self) -> BTreeSet<&str> {
        self.asked.iter().map(|a| a.file.as_str()).collect()
    }

    /// What suanPan has written, in one text: the name of each file and its last row. `read`
    /// gives the text of a file.
    pub fn gather(&self, read: &mut dyn FnMut(&str) -> Option<String>) -> Result<String, NoAnswer> {
        let mut out = String::new();
        for file in self.files() {
            let text = read(file);
            let last = text
                .iter()
                .flat_map(|t| t.lines().rev())
                .find(|l| !l.trim().is_empty());
            let row = last.ok_or_else(|| NoAnswer::of(file))?;
            // Writing into a String cannot fail.
            let _ = writeln!(out, "{file} {}", row.trim());
        }
        Ok(out)
    }

    /// Both numbers of every place, from what [`Deck::gather`] has put together.
    pub fn answers(&self, gathered: &str) -> Result<Vec<Pair>, NoAnswer> {
        let rows: BTreeMap<&str, &str> =
            gathered.lines().filter_map(|l| l.split_once(' ')).collect();
        let mut numbers: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        let mut out = Vec::new();
        for a in &self.asked {
            let none = || NoAnswer::of(&a.file);
            if !numbers.contains_key(a.file.as_str()) {
                let row = rows.get(a.file.as_str()).and_then(|r| after_time(r));
                numbers.insert(&a.file, row.ok_or_else(none)?);
            }
            let row = &numbers[a.file.as_str()];
            if row.len() < a.width {
                return Err(none());
            }
            out.push(Pair {
                what: a.what,
                id: a.id.clone(),
                ours: a.ours,
                theirs: a.of.iter().map(|(k, by)| row[*k] * by).sum(),
            });
        }
        Ok(out)
    }
}

/// The numbers of both calculations kind by kind: how far they are apart, and where the most.
pub fn compare(pairs: &[Pair]) -> Vec<Compared> {
    let round = |v: f64| Real((v * 1e3).round() / 1e3 + 0.0);
    let of = |what: What| {
        let all: Vec<&Pair> = pairs.iter().filter(|p| p.what == what).collect();
        let apart = |p: &Pair| (p.theirs - p.ours).abs();
        let largest = all.iter().map(|p| p.ours.abs()).fold(0.0, f64::max);
        // The first of the places where the difference is the largest.
        let most = all
            .iter()
            .rev()
            .max_by(|a, b| apart(a).total_cmp(&apart(b)))?;
        Some(Compared {
            what,
            places: all.len() as u64,
            largest: round(largest),
            apart: round(apart(most)),
            allowed: round(allowed(what, largest)),
            at: most.id.clone(),
            ours: round(most.ours),
            theirs: round(most.theirs),
        })
    };
    What::ALL.into_iter().filter_map(of).collect()
}

/// The numbers of a row of a plain recorder after its time; none when one is not a number.
fn after_time(row: &str) -> Option<Vec<f64>> {
    let number = |w: &str| w.parse::<f64>().ok().filter(|v| v.is_finite());
    let row: Option<Vec<f64>> = row.split_whitespace().map(number).collect();
    row.filter(|r| r.len() > 1).map(|r| r[1..].to_vec())
}

/// The files of the recorders: `R<tag>-<type><object>.txt`.
pub fn node_file(joint: usize) -> String {
    format!("R1-U{}.txt", joint + 1)
}

fn bar_file(bar: usize) -> String {
    format!("R2-BEAMS{}.txt", bar + 1)
}

fn plate_file(scheme: &Scheme, plate: usize) -> String {
    format!("R3-S{}.txt", scheme.bars.len() + plate + 1)
}

/// The orientation a beam of suanPan needs: `B3DL` applies its matrix of directions where its
/// transpose is due, which is right only for a symmetric matrix. For a bar along the unit vector
/// `x` that is `n = (x + e1) / |x + e1|`, `v = 2 (n·e3) n - e3`; for `x = -e1` it is `e3`.
fn orientation(x: V3) -> V3 {
    let n = [x[0] + 1.0, x[1], x[2]];
    let square = dot(n, n);
    if square < 1e-18 {
        return [0.0, 0.0, 1.0];
    }
    let twice = 2.0 * n[2] / square;
    [twice * n[0], twice * n[1], twice * n[2] - 1.0]
}

/// The axes of a beam of suanPan: x along it, `y = v x x`, `z = x x y`.
fn their_axes(x: V3) -> [V3; 3] {
    let y = cross(orientation(x), x);
    let l = dot(y, y).sqrt();
    let y = y.map(|v| v / l);
    [x, y, cross(x, y)]
}

/// The axes of a bar here ([`crate::bar::Placed`]).
fn our_axes(x: V3) -> [V3; 3] {
    let flat = (x[0] * x[0] + x[1] * x[1]).sqrt();
    let y = if flat < 1e-3 {
        [1.0, 0.0, 0.0]
    } else {
        [-x[1] / flat, x[0] / flat, 0.0]
    };
    [x, y, cross(x, y)]
}

fn direction(scheme: &Scheme, [a, b]: [usize; 2]) -> V3 {
    let d = minus(scheme.joints[b], scheme.joints[a]);
    let l = dot(d, d).sqrt();
    d.map(|v| v / l)
}

/// The three places through the thickness of a plate where its stresses are taken, and what each
/// weighs: the moment is the stress times its distance from the middle, and this rule is exact for
/// a straight line.
fn through(t: f64) -> [(f64, f64); 3] {
    crate::scheme::gauss3().map(|(xi, w)| (xi * t / 2.0, w * t / 2.0))
}

/// The force of a load at the joints next to it, by the lever along a bar and by the nearness to
/// the corners on a plate: `add` gets a joint, a force and the share of it that joint takes. The
/// moment of a load at a joint is left out.
pub fn by_lever(scheme: &Scheme, put: &Put, add: &mut dyn FnMut(usize, V3, f64)) {
    let length = |bar: usize| {
        let [a, b] = scheme.bars[bar].joints;
        let d = minus(scheme.joints[b], scheme.joints[a]);
        dot(d, d).sqrt()
    };
    let sides = |plate: usize| {
        let p = &scheme.plates[plate];
        let d = minus(scheme.joints[p.joints[2]], scheme.joints[p.joints[0]]);
        (p.joints, d[0], d[1])
    };
    let corners = |mx: f64, my: f64| {
        [
            (1.0 - mx) * (1.0 - my),
            mx * (1.0 - my),
            mx * my,
            (1.0 - mx) * my,
        ]
    };
    match *put {
        Put::Joint { joint, f, .. } => add(joint, f, 1.0),
        Put::Bar { bar, from, to, q } => {
            let (l, [a, b]) = (length(bar), scheme.bars[bar].joints);
            // The sum of the load and its middle.
            let long = to - from;
            for (q, at) in [(q[0], from + long / 3.0), (q[1], from + 2.0 * long / 3.0)] {
                // A straight line is two triangles, each with its weight at a third.
                add(a, q, long / 2.0 * (1.0 - at / l));
                add(b, q, long / 2.0 * at / l);
            }
        }
        Put::BarPoint { bar, at, f } => {
            let (l, [a, b]) = (length(bar), scheme.bars[bar].joints);
            add(a, f, 1.0 - at / l);
            add(b, f, at / l);
        }
        Put::Plate { plate, x, y, p } => {
            let (joints, a, b) = sides(plate);
            let (mx, my) = ((x[0] + x[1]) / 2.0 / a, (y[0] + y[1]) / 2.0 / b);
            let all = [0.0, 0.0, p * (x[1] - x[0]) * (y[1] - y[0])];
            for (j, part) in joints.into_iter().zip(corners(mx, my)) {
                add(j, all, part);
            }
        }
        Put::PlatePoint { plate, x, y, f } => {
            let (joints, a, b) = sides(plate);
            for (j, part) in joints.into_iter().zip(corners(x / a, y / b)) {
                add(j, f, part);
            }
        }
    }
}

/// The loads of every case together as forces and moments at the joints ([`by_lever`]).
pub fn at_joints(scheme: &Scheme) -> Vec<[f64; 6]> {
    let mut out = vec![[0.0; 6]; scheme.joints.len()];
    let mut turned: Vec<(usize, V3)> = Vec::new();
    for put in scheme.cases.iter().flatten() {
        by_lever(scheme, put, &mut |j, f, by| {
            for (to, v) in out[j].iter_mut().zip(f) {
                *to += v * by;
            }
        });
        if let Put::Joint { joint, m, .. } = *put {
            turned.push((joint, m));
        }
    }
    for (j, m) in turned {
        for (to, v) in out[j][3..].iter_mut().zip(m) {
            *to += v;
        }
    }
    out
}

/// Things of a model that are the same get one tag.
struct Tags {
    of: BTreeMap<Vec<u64>, usize>,
    next: usize,
    lines: String,
}

impl Tags {
    fn from(next: usize) -> Tags {
        Tags {
            of: BTreeMap::new(),
            next,
            lines: String::new(),
        }
    }

    /// The tag of `numbers`; the first time `line` writes what it is.
    fn tag(&mut self, numbers: &[f64], line: impl Fn(usize) -> String) -> usize {
        let key: Vec<u64> = numbers.iter().map(|v| (v + 0.0).to_bits()).collect();
        if let Some(tag) = self.of.get(&key) {
            return *tag;
        }
        let tag = self.next;
        self.next += 1;
        self.of.insert(key, tag);
        self.lines.push_str(&line(tag));
        self.lines.push('\n');
        tag
    }
}

/// The side and the modulus of the arms that hold the points of springs: stiffer than any pile by
/// more than ten thousand times.
const ARM_MM: f64 = 400.0;
const ARM_MPA: f64 = 3e8;

/// The length of the arm of a spring; none when it stands at its joint.
fn spring_arm(s: &Spring) -> Option<f64> {
    let long = dot(s.arm, s.arm).sqrt();
    (long > 1.0).then_some(long)
}

/// The objects suanPan is asked about: joints, bars and plates of the scheme, and the points of
/// springs behind the joints ([`point_of`]).
#[derive(Clone, Debug, Default)]
pub struct Objects {
    pub joints: Vec<usize>,
    pub bars: Vec<usize>,
    pub plates: Vec<usize>,
}

/// The model. The nodes are the joints in their order, then the points of the springs, then the
/// nodes that stand still; the elements are the bars, the plates, the arms and the springs. A
/// house stands on springs alone, so supports ([`Scheme::held`]) are not written.
pub fn model(scheme: &Scheme, asked: &Objects) -> String {
    called(HEAD, scheme, asked)
}

fn called(head: &str, scheme: &Scheme, asked: &Objects) -> String {
    let (joints, springs) = (scheme.joints.len(), scheme.springs.len());
    let point = |s: usize| joints + s + 1;
    let still = |s: usize| joints + springs + s + 1;
    let mut nodes = String::new();
    let mut elements = String::new();
    let mut materials = Tags::from(1);
    let mut axes = Tags::from(1);
    let mut element = 0;
    let mut next = || {
        element += 1;
        element
    };
    // Writing into a String cannot fail.
    let put = |to: &mut String, line: std::fmt::Arguments| {
        let _ = to.write_fmt(line);
        to.push('\n');
    };
    let three = |v: V3| format!("{} {} {}", v[0] + 0.0, v[1] + 0.0, v[2] + 0.0);
    for (i, at) in scheme.joints.iter().enumerate() {
        put(&mut nodes, format_args!("node {} {}", i + 1, three(*at)));
    }
    for b in &scheme.bars {
        let x = direction(scheme, b.joints);
        let v = orientation(x);
        let o = axes.tag(&[0.0, v[0], v[1], v[2]], |t| {
            format!("orientation B3DOSL {t} {}", three(v))
        });
        // Its first inertia is for what shifts it along its own y.
        let (theirs, ours) = (their_axes(x), our_axes(x));
        let level = dot(theirs[1], ours[1]).abs() > 0.5;
        let (iz, iy) = if level { (b.iz, b.iy) } else { (b.iy, b.iz) };
        put(
            &mut elements,
            format_args!(
                "element EB31OS {} {} {} {} {} {} {iz} {iy} {} 0 {o}",
                next(),
                b.joints[0] + 1,
                b.joints[1] + 1,
                b.e,
                b.g,
                b.area,
                b.it
            ),
        );
    }
    for p in &scheme.plates {
        let m = materials.tag(&[2.0, p.e, p.nu], |t| {
            format!("material Elastic2D {t} {} {}", p.e, p.nu)
        });
        let j = p.joints.map(|j| j + 1);
        put(
            &mut elements,
            format_args!(
                "element SGCMS {} {} {} {} {} {m} {}",
                next(),
                j[0],
                j[1],
                j[2],
                j[3],
                p.t
            ),
        );
    }
    let mut section = String::new();
    for (s, spring) in scheme.springs.iter().enumerate() {
        let at = scheme.joints[spring.joint];
        let to = three([0, 1, 2].map(|k| at[k] + spring.arm[k]));
        put(&mut nodes, format_args!("node {} {to}", still(s)));
        let mut held = spring.joint + 1;
        if let Some(long) = spring_arm(spring) {
            held = point(s);
            put(&mut nodes, format_args!("node {held} {to}"));
            let v = orientation(spring.arm.map(|v| v / long));
            let o = axes.tag(&[1.0, v[0], v[1], v[2]], |t| {
                format!("orientation B3DL {t} {}", three(v))
            });
            let m = materials.tag(&[1.0, ARM_MPA], |t| {
                format!("material Elastic1D {t} {ARM_MPA}")
            });
            section = format!("section Rectangle3D 1 {ARM_MM} {ARM_MM} {m}\n");
            put(
                &mut elements,
                format_args!("element B31 {} {} {held} 1 {o}", next(), spring.joint + 1),
            );
        }
        let k = spring
            .k
            .map(|k| materials.tag(&[1.0, k], |t| format!("material Elastic1D {t} {k}")));
        put(
            &mut elements,
            format_args!(
                "element Joint {} {held} {} {} {} {}",
                next(),
                still(s),
                k[0],
                k[1],
                k[2]
            ),
        );
        // A Joint gives its nodes no names of freedoms; a mass of nothing does. It is counted
        // among the elements.
        put(
            &mut elements,
            format_args!("mass {} {} 0 1 2 3", next(), still(s)),
        );
    }
    let mut loads = String::new();
    let mut load = 0;
    for (j, f) in at_joints(scheme).iter().enumerate() {
        for (v, name) in f.iter().zip(["U1", "U2", "U3", "UR1", "UR2", "UR3"]) {
            // To a millionth of a newton: the rest is noise of the sums.
            let v = (v * 1e6).round() / 1e6;
            if v != 0.0 {
                load += 1;
                put(
                    &mut loads,
                    format_args!("cload {load} 0 {v} {name} {}", j + 1),
                );
            }
        }
    }
    let list = |v: &[usize], from: usize| -> String {
        v.iter().map(|i| format!(" {}", i + from)).collect()
    };
    let mut recorders = String::new();
    let mut saved = String::new();
    let bars = scheme.bars.len();
    for (tag, what, objects) in [
        (1, "Node U", list(&asked.joints, 1)),
        (2, "Element BEAMS", list(&asked.bars, 1)),
        (3, "Element S", list(&asked.plates, bars + 1)),
    ] {
        if !objects.is_empty() {
            put(
                &mut recorders,
                format_args!("plainrecorder {tag} {what}{objects}"),
            );
            let _ = write!(saved, " {tag}");
        }
    }
    let grounds: String = (0..springs).map(|s| format!(" {}", still(s))).collect();
    format!(
        "# {head}\n{}{section}{}{nodes}{elements}fix 1 P{grounds}\n{loads}{recorders}{STEP}\
         save recorder{saved}\nexit\n",
        materials.lines, axes.lines
    )
}

const HEAD: &str = "A house of Sikkatu for suanPan: every load at once. mm, N, MPa.";
const PUSHED: &str = "A house of Sikkatu for suanPan: pushed in its modes. mm, N, MPa.";

/// One step of a linear system; the matrix of its equations is kept as a band by half, which a
/// house of any size here has room for.
const STEP: &str = "step static 1 1
set ini_step_size 1
set fixed_step_size true
set symm_mat true
set band_mat true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
";

/// Asks how far a joint has gone down.
pub fn down(id: &str, joint: usize, ours: f64) -> Asked {
    Asked {
        what: What::Down,
        id: id.to_string(),
        ours,
        file: node_file(joint),
        width: 6,
        of: vec![(2, -1.0)],
    }
}

/// Asks how far a joint has gone along X (0) or along Y (1), mm.
pub fn sway(id: &str, joint: usize, axis: usize, ours: f64) -> Asked {
    Asked {
        what: What::Sway,
        id: id.to_string(),
        ours,
        file: node_file(joint),
        width: 6,
        of: vec![(axis, 1.0)],
    }
}

/// Asks what the spring `s` carries, kN: its point goes down with its joint and turns with it.
pub fn pile(scheme: &Scheme, s: usize, id: &str, ours: f64) -> Asked {
    Asked {
        what: What::Pile,
        id: id.to_string(),
        ours,
        file: node_file(point_of(scheme, s)),
        width: 6,
        of: vec![(2, -scheme.springs[s].k[2] / 1e3)],
    }
}

/// The node of the point a spring holds, among the joints.
pub fn point_of(scheme: &Scheme, s: usize) -> usize {
    match spring_arm(&scheme.springs[s]) {
        Some(_) => scheme.joints.len() + s,
        None => scheme.springs[s].joint,
    }
}

/// Asks for the force along a bar, kN.
pub fn axial(bar: usize, id: &str, ours: f64) -> Asked {
    Asked {
        what: What::Axial,
        id: id.to_string(),
        ours,
        file: bar_file(bar),
        width: 9,
        of: vec![(0, 1e-3)],
    }
}

/// Asks for what bends a bar at one of its ends, kN·m: `ours` are `my` and `mz` there.
///
/// `BEAMS` gives the force along the bar and the moments the joints put on its ends: about z at
/// the first and the second, about y at both, then the torsion.
pub fn bend(scheme: &Scheme, bar: usize, id: &str, second: bool, ours: [f64; 2]) -> [Asked; 2] {
    let x = direction(scheme, scheme.bars[bar].joints);
    let (theirs, own) = (their_axes(x), our_axes(x));
    let (about_z, about_y) = if second { (2, 4) } else { (1, 3) };
    // The moment on the first end is that of the section by the hand of our y, and against that
    // of our z; on the second end the other way round.
    let sign = if second { -1.0 } else { 1.0 };
    let asked = |ours: f64, axis: V3, sign: f64| Asked {
        what: What::Bend,
        id: id.to_string(),
        ours,
        file: bar_file(bar),
        width: 9,
        of: vec![
            (about_z, sign * dot(theirs[2], axis) / 1e6),
            (about_y, sign * dot(theirs[1], axis) / 1e6),
        ],
    };
    [asked(ours[0], own[1], sign), asked(ours[1], own[2], -sign)]
}

/// Asks for the moments in the middle of a plate that bars along X and along Y take, kN·m/m.
///
/// `S` gives stresses at five points of the plate, the first of them its middle, at each at three
/// places through its thickness: along X, along Y, across it (nothing) and the shear. A moment
/// that stretches the bottom has its tension below the middle.
pub fn slab(scheme: &Scheme, plate: usize, id: &str, ours: [f64; 2]) -> [Asked; 2] {
    let t = scheme.plates[plate].t;
    let asked = |way: usize| Asked {
        what: What::Slab,
        id: id.to_string(),
        ours: ours[way],
        file: plate_file(scheme, plate),
        width: 60,
        of: through(t)
            .into_iter()
            .enumerate()
            .map(|(k, (z, w))| (4 * k + way, -z * w / 1e3))
            .collect(),
    };
    [asked(0), asked(1)]
}
