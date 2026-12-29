// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of a house for the machines that cut and bend them: a file in the format of the BVBS
//! (guideline for the exchange of reinforcement data 3.1), one `BF2D` record for every position.
//!
//! A record is one line of ASCII. Its head `H` names the project, the schedule, the position, how
//! long a bar is, how many there are, what one weighs, its diameter, its steel and what it is bent
//! round; its geometry `G` tells the legs one after another, each over its outer faces, with the
//! turn after it (to the left above zero, nought after the last one); and `C` is the sum by which
//! the machine tells that the line came through whole.

use sikkatu_model::canonical::content_hash;
use sikkatu_model::rebar::{Position, Rebar};

use super::steel::{kg_m, Bars};

/// The legs of a bar over its outer faces, mm, each with the turn after it, degrees.
///
/// The axis of the file of bars has sharp corners. At a turn of up to a right angle a leg goes on
/// to where its outer face meets that of the next one; at a sharper one, as of the hook of a
/// stirrup, to the farthest place of the bend.
pub fn legs(p: &Position) -> Vec<(f64, f64)> {
    let at: Vec<[f64; 2]> = p.axis_mm.iter().map(|q| [q[0].0, q[1].0]).collect();
    let d = p.d_mm as f64;
    let r = p.mandrel_mm.map_or(0.0, |m| m.0 / 2.0) + d / 2.0;
    let way = |i: usize| [at[i + 1][0] - at[i][0], at[i + 1][1] - at[i][1]];
    let count = at.len().saturating_sub(1);
    let turn = |i: usize| -> f64 {
        let ([ax, ay], [bx, by]) = (way(i), way(i + 1));
        libm::atan2(ax * by - ay * bx, ax * bx + ay * by)
    };
    let turns: Vec<f64> = (0..count.saturating_sub(1)).map(turn).collect();
    let past = |t: Option<&f64>| -> f64 {
        let Some(t) = t.map(|t| t.abs()) else {
            return 0.0;
        };
        let half = libm::tan(t / 2.0);
        if t <= std::f64::consts::FRAC_PI_2 + 1e-6 {
            half * d / 2.0
        } else {
            r + d / 2.0 - r * half
        }
    };
    (0..count)
        .map(|i| {
            let [x, y] = way(i);
            let before = i.checked_sub(1).and_then(|i| turns.get(i));
            let long = (x * x + y * y).sqrt() + past(before) + past(turns.get(i));
            (long, turns.get(i).map_or(0.0, |t| t.to_degrees()))
        })
        .collect()
}

/// The name of the schedule in the records: by the bars and where they lie, whatever run they were
/// chosen in, so the same bars have the same records.
pub fn schedule(r: &Rebar) -> String {
    let hash = content_hash(&(&r.positions, &r.sets));
    let hash = hash.map(|h| h.as_str()[..12].to_string());
    format!("rebar-{}", hash.unwrap_or_default())
}

/// Letters a machine reads, none of those that part the fields.
fn plain(s: &str) -> String {
    let fits = |c: &char| c.is_ascii_graphic() && *c != '@';
    s.chars().filter(fits).collect()
}

/// The sum at the end of a record `line`, up to the `C` before it.
pub fn check_sum(line: &str) -> u32 {
    96 - line.bytes().map(u32::from).sum::<u32>() % 32
}

fn record(b: &Bars, p: &Position, project: &str, schedule: &str) -> String {
    let legs: Vec<(i64, f64)> = legs(p)
        .into_iter()
        .map(|(l, w)| (l.round() as i64, w))
        .collect();
    let long: i64 = legs.iter().map(|l| l.0).sum();
    let angle = |w: f64| {
        let tenth = (w * 10.0).round() / 10.0;
        if tenth.fract() == 0.0 {
            format!("{}", tenth as i64)
        } else {
            format!("{tenth:.1}")
        }
    };
    let geometry: String = legs
        .iter()
        .map(|(l, w)| format!("l{l}@w{}@", angle(*w)))
        .collect();
    let round = p.mandrel_mm.map_or(0.0, |m| m.0);
    let kg = p.length_mm as f64 / 1000.0 * kg_m(p.d_mm);
    let line = format!(
        "BF2D@Hj{project}@r{schedule}@ia@p{}@l{long}@n{}@e{kg:.3}@d{}@g{}@s{round}@v@G{geometry}C",
        p.pos,
        p.n,
        p.d_mm,
        plain(b.grade(p.ties)),
    );
    let sum = check_sum(&line);
    format!("{line}{sum}@\r\n")
}

/// `rebar.abs`: the positions of the house `project` by the design of the run `schedule`.
pub fn file(b: &Bars, project: &str, schedule: &str) -> String {
    let name = plain(project);
    let name = if name.is_empty() { "SIKKATU" } else { &name };
    let all = b.rebar.positions.iter();
    all.map(|p| record(b, p, name, &plain(schedule))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples of the guideline.
    #[test]
    fn the_sums_of_the_guideline() {
        let bars = [
            ("BF2D@HjTestPDF@r417@ia@p1@l1000@n10@e0.888@d12@gB500A@s48@v@Gl400@w90@l600@w0@C", 72),
            ("BF2D@HjTestPDF@r417@ia@p1@l800@n10@e0.710@d12@gB500A@s48@v@Gl100@w180@l600@w180@l100@w0@C", 71),
            ("BF2D@HjTestPDF@r417@ia@p1@l500000@n1@e444.000@d12@gB500A@s48@v@Gl500000@w0@C", 81),
            ("abcde@C", 78),
        ];
        for (line, sum) in bars {
            assert_eq!(check_sum(line), sum, "{line}");
        }
    }
}
