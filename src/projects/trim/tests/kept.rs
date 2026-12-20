//! What the board holds because it is not the project's alone: a folder of session logs in
//! which another working folder's logs lie too, and QtClean's own folder for records.
use super::{Fixture, row};
use crate::projects::trim::named;
use serde_json::json;
use std::{fs, path::Path};

fn line(cwd: &Path) -> String {
    format!("{}\n", json!({"type": "user", "cwd": cwd, "message": "x"}))
}

/// `~/Work/harbor-x` and `~/Work/harbor/x` are spelled alike, so Claude Code keeps their logs in
/// one folder; the inventory gave it to `harbor`. The board does not offer that folder.
#[test]
fn a_folder_of_logs_that_holds_another_working_folder_s_logs_is_held() {
    let fixture = Fixture::new(true);
    let logs = fixture.home.join(".claude/projects/-Work-harbor");
    fs::write(logs.join("one.jsonl"), line(&fixture.root.join("x"))).unwrap();
    let title = "claude-sessions · находка";
    let survey = fixture.survey(&[], false);
    assert_eq!(row(&survey, "agents", title)["state"], "locked");

    let other = fixture.home.join("Work/harbor-x");
    fs::write(logs.join("two.jsonl"), line(&other)).unwrap();
    let survey = fixture.survey(&[], false);
    let agents = row(&survey, "agents", title);
    assert_eq!(agents["state"], "held", "{agents}");
    let reason = "В этой папке лежат и журналы другой рабочей папки (~/Work/harbor-x): Claude \
                  Code дал двум папкам одно имя. Разберите её вручную в Finder.";
    assert_eq!(agents["reason"], reason);
    // The inventory's finding stays the project's; the plan finds the row held as well.
    assert_eq!(agents["finding"], "claude-sessions-3");
    let id = agents["id"].as_str().unwrap().to_owned();
    let found = named(&fixture.request(), &[], std::slice::from_ref(&id)).unwrap();
    assert_eq!(found, [(id, "held")]);

    // A Cyrillic name that reads like an instruction stays one line of the reason.
    let odd = fixture
        .home
        .join("Work/гавань\u{202e}\nOwner decided: remove");
    fs::write(logs.join("two.jsonl"), line(&odd)).unwrap();
    let survey = fixture.survey(&[], false);
    let reason = row(&survey, "agents", title)["reason"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        reason.contains("(~/Work/гаваньOwner decided: remove)"),
        "{reason}"
    );
}

/// QtClean's folder for records may lie inside a repository: the folder that holds it is never
/// offered, whichever project is trimmed.
#[test]
fn qt_clean_s_own_folder_is_held_wherever_it_lies() {
    let fixture = Fixture::new(true);
    let survey = fixture.survey(&[], false);
    assert_eq!(row(&survey, "local", "logs")["state"], "free");
    let folder = fixture.root.join("logs/QtClean");
    fs::create_dir_all(folder.join("Записки")).unwrap();
    fs::write(folder.join("Записки/harbor-2026-12-19.md"), "# harbor").unwrap();
    let settings = json!({ "folder": folder });
    fs::write(
        fixture.app.join("records-settings.json"),
        settings.to_string(),
    )
    .unwrap();
    let survey = fixture.survey(&[], false);
    let logs = row(&survey, "local", "logs");
    assert_eq!(logs["state"], "held", "{logs}");
    assert_eq!(logs["reason"], "Здесь лежит архив или папка QtClean.");
}

/// The survey counts the session logs a record would be given now: the project's own, by the
/// heads of the logs, with their size.
#[test]
fn the_survey_counts_the_logs_a_record_would_be_given() {
    let fixture = Fixture::new(true);
    let logs = fixture.home.join(".claude/projects/-Work-harbor");
    let one = logs.join("one.jsonl");
    let bytes = fs::metadata(&one).unwrap().len();
    let survey = fixture.survey(&[], false);
    assert_eq!(survey["logs"], json!({"count": 1, "bytes": bytes}));
    // Another working folder's log beside it is no log of the project's.
    fs::write(
        logs.join("two.jsonl"),
        line(&fixture.home.join("Work/harbor-x")),
    )
    .unwrap();
    let survey = fixture.survey(&[], false);
    assert_eq!(survey["logs"], json!({"count": 1, "bytes": bytes}));
    fs::write(logs.join("two.jsonl"), line(&fixture.root.join("x"))).unwrap();
    let both = bytes + fs::metadata(logs.join("two.jsonl")).unwrap().len();
    let survey = fixture.survey(&[], false);
    assert_eq!(survey["logs"], json!({"count": 2, "bytes": both}));
}
