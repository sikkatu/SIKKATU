// SPDX-License-Identifier: AGPL-3.0-or-later
//! The words of a finding as the user knows the house (PR 6.9). A finding calls a part of the
//! model by its id, and `spc-15` says nothing to somebody who looks at a plan with "Bathroom 3"
//! on it. So on the screen a room has its name, with the storey where another room is called the
//! same; a column, a beam and a point of the plan have the labels of the axes that are beside the
//! plan, as in the sentences of the analysis: `4/B`. What no picture names keeps its id.

use sikkatu_model::{GridDir, Project};
use sikkatu_verify::plan::fill;

use crate::screen::words;

/// `text` with the parts of `p` by their names. With `ids` each of them has its id behind it, for
/// the model of the conversation: it asks for a part by that.
pub(crate) fn by_names(p: &Project, text: &str, ids: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        // An id is a word of its own.
        let word = !out.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '-');
        let Some((said, name)) = named(p, rest, ids).filter(|_| word) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        out.push_str(&name);
        if ids {
            let id = said.trim_start_matches('(').trim_end_matches(')');
            out.push_str(&format!(" ({id})"));
        }
        rest = &rest[said.len()..];
    }
    out
}

/// The part of the house or the point of its plan `rest` begins with, as it is written there, and
/// its name.
fn named<'t>(p: &Project, rest: &'t str, ids: bool) -> Option<(&'t str, String)> {
    if let Some(inner) = rest.strip_prefix('(') {
        let (x, after) = inner.split_once(", ")?;
        let (y, _) = after.split_once(')')?;
        let said = &rest[..x.len() + y.len() + "(, )".len()];
        return Some((said, crossing(p, x.parse().ok()?, y.parse().ok()?)?));
    }
    let id = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let said = &rest[..rest.find(|c| !id(c)).unwrap_or(rest.len())];
    if !said.contains('-') {
        return None;
    }
    let s = &p.structure;
    let column = || {
        let mut all = s.columns.iter();
        all.find(|c| c.id.as_str() == said)
            .map(|c| p.axes_at(&c.node))
    };
    let beam = || {
        let mut all = s.beams.iter();
        all.find(|b| b.id.as_str() == said)
            .map(|b| p.axes_from(&b.a, &b.b))
    };
    let name = room(p, said, ids).or_else(column).or_else(beam)?;
    Some((said, name))
}

/// The labels of the axes that cross at a point of the plan.
fn crossing(p: &Project, x: i64, y: i64) -> Option<String> {
    let axis = |dir: GridDir, at: i64| {
        let mut all = p.grid.iter();
        all.find(|g| g.dir == dir && g.pos_mm.0 == at)
            .map(|g| g.label.as_str())
    };
    Some(format!("{}/{}", axis(GridDir::X, x)?, axis(GridDir::Y, y)?))
}

fn room(p: &Project, id: &str, ids: bool) -> Option<String> {
    let rooms = &p.arch.spaces;
    let own = rooms.iter().find(|s| s.id.as_str() == id)?;
    let name = own.name.trim();
    if name.is_empty() {
        return None;
    }
    let same = rooms.iter().filter(|s| s.name.trim() == name).count() > 1;
    let storey = p.levels.iter().find(|l| l.id == own.level);
    let storey = storey.filter(|_| same && !ids);
    let mut vars = vec![("name", name.to_string())];
    vars.extend(storey.map(|l| ("storey", l.name.clone())));
    let key = match storey {
        Some(_) => "room_on",
        None => "room",
    };
    Some(fill(words()["named"][key].as_str()?, &vars))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::from_json_str;
    use sikkatu_model::lang::{with, Lang};

    /// The house of two storeys: `spc-1` and `spc-10` and more, two halls.
    fn house() -> Project {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-b/project.json"
        );
        from_json_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn a_room_has_its_name() {
        let mut p = house();
        let of = |p: &mut Project, n: usize, name: &str| {
            p.arch.spaces[n].name = name.into();
            p.arch.spaces[n].id.to_string()
        };
        let (a, b) = (of(&mut p, 0, "Kitchen"), of(&mut p, 1, "Bath 3"));
        let say = |p: &Project, text: &str, ids: bool| with(Lang::En, || by_names(p, text, ids));
        let text = format!("The area of room {a} is low, of {b}, {a}.");
        assert_eq!(
            say(&p, &text, false),
            "The area of room \u{201c}Kitchen\u{201d} is low, of \u{201c}Bath 3\u{201d}, \u{201c}Kitchen\u{201d}."
        );
        assert_eq!(
            say(&p, &format!("room {b}: 5 m"), true),
            format!("room \u{201c}Bath 3\u{201d} ({b}): 5 m")
        );
        // Neither a part of a longer id, nor one that is not there, nor a room without a name.
        for text in [format!("{a}99"), format!("x{a}"), "spc-999".into()] {
            assert_eq!(say(&p, &text, false), text);
        }
        of(&mut p, 0, " ");
        assert_eq!(say(&p, &a, false), a);
        // Two of one name: which of them, by its storey.
        of(&mut p, 0, "Bath 3");
        let storey = p.arch.spaces[1].level.clone();
        let storey = p.levels.iter().find(|l| l.id == storey).unwrap();
        assert_eq!(
            say(&p, &b, false),
            format!("\u{201c}Bath 3\u{201d} ({})", storey.name)
        );
        assert_eq!(say(&p, &b, true), format!("\u{201c}Bath 3\u{201d} ({b})"));
    }

    #[test]
    fn what_stands_on_axes_has_their_labels() {
        let p = house();
        let c = &p.structure.columns[0];
        let b = &p.structure.beams[0];
        let at = |id: &sikkatu_model::GrdId| {
            let g = p.grid.iter().find(|g| &g.id == id).unwrap();
            (g.pos_mm.0, g.label.clone())
        };
        let ((x, one), (y, two)) = (at(&c.node.x), at(&c.node.y));
        assert_eq!(by_names(&p, c.id.as_str(), false), format!("{one}/{two}"));
        assert_eq!(
            by_names(&p, &format!("({x}, {y})"), false),
            format!("{one}/{two}")
        );
        assert_eq!(
            by_names(&p, &format!("at ({x}, {y})."), true),
            format!("at {one}/{two} ({x}, {y}).")
        );
        assert_eq!(
            by_names(&p, &format!("{}: 5", b.id), false),
            format!("{}: 5", p.axes_from(&b.a, &b.b))
        );
        // Beside an axis, and brackets with other words in them.
        for text in [
            format!("({}, {y})", x + 1),
            "(a, b) (1".into(),
            "(1, 2".into(),
        ] {
            assert_eq!(by_names(&p, &text, false), text);
        }
    }
}
