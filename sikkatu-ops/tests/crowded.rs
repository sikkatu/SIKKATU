// SPDX-License-Identifier: AGPL-3.0-or-later
//! Houses shaped like a U where the bars of one part had been in the way of those of another, or
//! had come out of the concrete (PR 5.6): each from its loads to its bars, and nothing wrong with
//! them by the check, that has rules of its own.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::from_json_str;
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Store};

fn ok(op: &str, project: &Path) -> Value {
    let mut c = Call::new(op);
    c.args = json!({});
    c.project = Some(project.display().to_string());
    c.llm = Some("off".into());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert!(r.ok, "{op}: {}", r.to_json());
    r.result.unwrap()
}

/// What the check finds in the bars of a house of `tests/crowded`.
fn wrong(name: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/crowded")
        .join(name);
    let house = from_json_str(&fs::read_to_string(file).unwrap()).unwrap();
    Store::create(dir.path(), &house).unwrap();
    for op in ["loads.build", "solve.run", "design.run"] {
        ok(op, dir.path());
    }
    let found = ok("verify.all", dir.path());
    let issues = found["issues"].as_array().unwrap().iter();
    let issues = issues.filter(|i| i["code"] == "detailing-violation");
    issues.map(|i| i["message"].to_string()).collect()
}

/// One test for each, so that they go side by side.
macro_rules! houses {
    ($($name:ident $file:literal;)*) => {$(
        #[test]
        fn $name() {
            assert_eq!(wrong($file), Vec::<String>::new());
        }
    )*};
}

houses! {
    a_second_row_keeps_off_the_beams_across "k01.json";
    a_bar_goes_down_as_far_as_it_is_counted_on "k02.json";
    laps_beside_laps_of_the_next_bars "k03.json";
    a_bar_ends_before_the_stair_beside_it "k04.json";
    a_bar_goes_past_a_corner_of_the_raft "k05.json";
    a_post_leaves_the_stirrups_their_places "k06.json";
    two_bars_at_the_edge_of_a_landing "k07.json";
    a_second_row_under_the_beam_behind "k08.json";
}
