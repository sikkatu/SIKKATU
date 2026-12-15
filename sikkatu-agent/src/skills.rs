// SPDX-License-Identifier: AGPL-3.0-or-later
//! The skills: `data/skills/<name>.md`, a header between two `---` lines (`name`, `when`:
//! the stages or operations it is for) and the instructions. A skill is attached by the
//! state of the project, never by the choice of the model, so what a request holds
//! follows from the data and repeats. PR 3.6 brings `brief-dialog` (the stages `input`
//! and `summary`) and `plan-review` (`plan` and `edit`); the files are also what
//! `GET /skills` and the prompts of MCP give out with phase 6.

use std::sync::OnceLock;

/// The skill files, compiled in: `(name, text)`.
pub const SKILL_FILES: [(&str, &str); 2] = [
    (
        "brief-dialog",
        include_str!("../../data/skills/brief-dialog.md"),
    ),
    (
        "plan-review",
        include_str!("../../data/skills/plan-review.md"),
    ),
];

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
    skills()
        .iter()
        .filter(|s| s.when.iter().any(|w| w == stage))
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
                assert!(sikkatu_ops::Stage::parse(w).is_some(), "{name}: {w}");
            }
            assert!(!s.body.is_empty());
        }
        let names =
            |st: &str| -> Vec<String> { for_stage(st).iter().map(|s| s.name.clone()).collect() };
        assert_eq!(names("input"), ["brief-dialog"]);
        assert_eq!(names("edit"), ["plan-review"]);
        assert!(names("structure").is_empty());
        assert!(parse_skill("---\nname: x\n---\nbody").is_err());
    }
}
