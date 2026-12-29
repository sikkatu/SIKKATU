// SPDX-License-Identifier: AGPL-3.0-or-later
//! The skills: `data/skills/<name>.md`, a header between two `---` lines (`name`, `when`:
//! the stages or the states of the project it is for) and the instructions. A skill is
//! attached by the state of the project, never by the choice of the model, so what a
//! request holds follows from the data and repeats. PR 3.6 brings `brief-dialog` (the
//! stages `input` and `summary`) and `plan-review` (`plan` and `edit`); PR 3.9
//! `geology-from-report`, for the state `geology-draft` (a draft of `geology.read` waits
//! in `inputs/geology.draft.json`, whatever the stage); PR 4.2 `structure`, for the stages
//! `edit`, where the frame is the next step, and `structure`; PR 8.5 `design-vrf`, for the
//! state `cooling` (somebody has asked how much cooling the rooms need).
//!
//! The files are also what an outside agent reads (`GET /skills` of the HTTP server, PR
//! 6.7; the prompts of MCP), so they are here, where both the dialogue and the servers
//! reach them. `call-protocol` (PR 6.7) is for such an agent alone ([`CLIENT`]): how to
//! wait for a long operation, and what to do when an answer is lost.

use std::sync::OnceLock;

/// The skill files, compiled in: `(name, text)`.
pub const SKILL_FILES: [(&str, &str); 6] = [
    (
        "brief-dialog",
        include_str!("../../data/skills/brief-dialog.md"),
    ),
    (
        "call-protocol",
        include_str!("../../data/skills/call-protocol.md"),
    ),
    (
        "design-vrf",
        include_str!("../../data/skills/design-vrf.md"),
    ),
    (
        "geology-from-report",
        include_str!("../../data/skills/geology-from-report.md"),
    ),
    (
        "plan-review",
        include_str!("../../data/skills/plan-review.md"),
    ),
    ("structure", include_str!("../../data/skills/structure.md")),
];

/// The states of a project a skill may be for besides the stages: `cooling`, the loads of
/// the rooms are there (`cooling` of `project.status`), so its air conditioners can be
/// chosen; `geology-draft`, a draft of a report waiting for the answers of the user
/// (`geology_draft`).
pub const STATES: [&str; 2] = ["cooling", "geology-draft"];

/// What a skill is for that no stage of a project brings to the dialogue: a program that
/// calls Sikkatu from outside (PR 6.7).
pub const CLIENT: &str = "client";

/// One skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    /// The stages (or operations) the skill is for.
    pub when: Vec<String>,
    pub body: String,
}

/// Reads a skill from its text.
pub fn parse_skill(text: &str) -> Result<Skill, String> {
    let rest = text.strip_prefix("---\n").ok_or("no header")?;
    let (head, body) = rest
        .split_once("\n---\n")
        .ok_or("the header is not closed")?;
    let (mut name, mut when) = (None, None);
    for line in head.lines() {
        let (k, v) = line.split_once(':').ok_or("a header line without ':'")?;
        match k.trim() {
            "name" => name = Some(v.trim().to_string()),
            "when" => {
                when = Some(
                    v.split(',')
                        .map(|w| w.trim().to_string())
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>(),
                )
            }
            other => return Err(format!("unknown header key {other}")),
        }
    }
    let when = when.ok_or("no when")?;
    if when.is_empty() {
        return Err("when names nothing".into());
    }
    Ok(Skill {
        name: name.ok_or("no name")?,
        when,
        body: body.trim().to_string(),
    })
}

/// Every skill, in the order of [`SKILL_FILES`].
pub fn skills() -> &'static [Skill] {
    static S: OnceLock<Vec<Skill>> = OnceLock::new();
    S.get_or_init(|| {
        SKILL_FILES
            .iter()
            .map(|(name, text)| {
                parse_skill(text).unwrap_or_else(|e| panic!("data/skills/{name}.md: {e}"))
            })
            .collect()
    })
}

/// The skills of a stage.
pub fn for_stage(stage: &str) -> Vec<&'static Skill> {
    for_state(stage, &[])
}

/// The skills of a stage and of the states of [`STATES`] the project is in.
pub fn for_state(stage: &str, states: &[&str]) -> Vec<&'static Skill> {
    skills()
        .iter()
        .filter(|s| {
            s.when
                .iter()
                .any(|w| w == stage || states.contains(&w.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skills_are_the_files_of_data_skills() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/skills");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        on_disk.sort();
        let listed: Vec<String> = SKILL_FILES.iter().map(|(n, _)| format!("{n}.md")).collect();
        assert_eq!(on_disk, listed);
        for (s, (name, _)) in skills().iter().zip(SKILL_FILES) {
            assert_eq!(s.name, name);
            for w in &s.when {
                assert!(
                    crate::Stage::parse(w).is_some() || STATES.contains(&w.as_str()) || w == CLIENT,
                    "{name}: {w}"
                );
            }
            assert!(!s.body.is_empty());
        }
        let names =
            |st: &str| -> Vec<String> { for_stage(st).iter().map(|s| s.name.clone()).collect() };
        assert_eq!(names("input"), ["brief-dialog"]);
        assert_eq!(names("plan"), ["plan-review"]);
        assert_eq!(names("edit"), ["plan-review", "structure"]);
        // A draft of a report brings its skill to any stage.
        let with = |st: &str| -> Vec<String> {
            for_state(st, &["geology-draft"])
                .iter()
                .map(|s| s.name.clone())
                .collect()
        };
        assert_eq!(
            with("edit"),
            ["geology-from-report", "plan-review", "structure"]
        );
        assert_eq!(with("structure"), ["geology-from-report", "structure"]);
        assert_eq!(names("structure"), ["structure"]);
        // So do the loads of the rooms.
        let cooled = for_state("structure", &["cooling"]);
        let cooled: Vec<&str> = cooled.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(cooled, ["design-vrf", "structure"]);
        // What an outside program has to know never goes to the dialogue.
        assert_eq!(names(CLIENT), ["call-protocol"]);
        assert!(crate::Stage::parse(CLIENT).is_none() && !STATES.contains(&CLIENT));
        assert!(parse_skill("---\nname: x\n---\nbody").is_err());
    }
}
