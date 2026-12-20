//! A folder that holds other projects of the inventory keeps its look to what is its own: the
//! nested projects have boards of their own, and nothing of them is walked, listed or counted.
use super::Fixture;
use crate::{
    model::digest,
    projects::trim::look::{Scope, local::BUDGET},
};
use serde_json::json;
use std::path::Path;

/// 19 December 2026, noon UTC.
const NOW: u64 = 1_797_681_600;

#[test]
fn a_folder_that_holds_projects_never_walks_into_them() {
    let mut fixture = Fixture::new(true);
    let roots = ["one", "two"].map(|name| fixture.nest(name));
    fixture.save();
    let scope = Scope {
        tails: false,
        measure: true,
        budget: BUDGET,
    };
    let survey = fixture.looked(&[], scope, |look| look.survey().unwrap());
    let brief = survey.brief(&survey.inside(), None, NOW);
    let value = serde_json::to_value(&survey).unwrap();
    // A walk into either nested project would have failed in its closed folder, and the size
    // of the folder would be unknown; the nested projects' four megabytes are not in it.
    let bytes = value["bytes"]
        .as_u64()
        .expect("the folder's own size is whole");
    assert!(bytes < 2_000_000, "{bytes}");
    assert_eq!(value["nested"], 2, "{value}");
    let rows = value["groups"].as_array().unwrap().iter();
    let rows = rows.flat_map(|group| group["rows"].as_array().unwrap());
    for row in rows {
        let path = row["path"].as_str().map(Path::new);
        let theirs = path.is_some_and(|path| roots.iter().any(|root| path.starts_with(root)));
        assert!(!theirs, "{row}");
    }
    let note = "Inside it are 2 other projects of the inventory: not looked at and not counted.";
    assert!(brief.lines().any(|line| line == note), "{brief}");
}

/// Only the outermost nested projects that are still there count: one inside another is part
/// of it, and one gone since the inventory is none.
#[test]
fn only_the_outermost_nested_projects_still_there_count() {
    let mut fixture = Fixture::new(true);
    fixture.nest("one");
    fixture.nest("one/inner");
    let gone = fixture.root.join("gone");
    let id = digest(gone.as_os_str().as_encoded_bytes());
    fixture
        .others
        .push(json!({"id": id, "path": gone, "links": []}));
    fixture.save();
    let value = fixture.survey(&[], false);
    assert_eq!(value["nested"], 1, "{value}");
}

/// The folders of the nested projects that no walk can enter are opened again when the fixture
/// goes, whatever the test did: nothing of it stays behind.
#[test]
fn a_fixture_with_nested_projects_leaves_nothing_behind() {
    let mut fixture = Fixture::new(true);
    fixture.nest("one");
    let home = fixture.home.clone();
    drop(fixture);
    assert!(!home.exists());
}

#[test]
fn a_folder_that_holds_no_project_says_nothing_of_nested_ones() {
    let fixture = Fixture::new(true);
    let value = fixture.survey(&[], false);
    assert!(value.get("nested").is_none(), "{value}");
}
