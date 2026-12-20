//! Whose session logs are which: Claude Code keeps the logs of working folders spelled alike in
//! one folder, so the board knows a log by the working folder written at its head.
use crate::bench::{Bench, answer};

/// The inventory gave both folders of logs to `harbor`, but each holds another working
/// folder's logs too: `~/Work_harbor`'s, and `~/Work/harbor-я`'s. The board holds both and
/// says whose logs lie in them.
#[test]
fn the_board_holds_a_folder_of_logs_another_working_folder_shares() {
    let bench = Bench::new();
    let survey = answer(&bench.about("survey", &bench.root, &[]).output().unwrap());
    let groups = survey["groups"].as_array().unwrap();
    let agents = groups.iter().find(|group| group["id"] == "agents").unwrap();
    let stores = bench.home.join(".claude");
    let mut held: Vec<(&str, &str)> = agents["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            row["path"]
                .as_str()
                .is_some_and(|p| p.starts_with(stores.to_str().unwrap()))
        })
        .map(|row| {
            (
                row["state"].as_str().unwrap(),
                row["reason"].as_str().unwrap(),
            )
        })
        .collect();
    held.sort();
    let reason = |other: &str| {
        format!(
            "В этой папке лежат и журналы другой рабочей папки ({other}): Claude Code дал двум \
             папкам одно имя. Разберите её вручную в Finder."
        )
    };
    let (first, second) = (reason("~/Work/harbor-я"), reason("~/Work_harbor"));
    let mut expected = [("held", first.as_str()), ("held", second.as_str())];
    expected.sort();
    assert_eq!(held, expected);
}

/// The survey counts the logs `--sessions` would give: those of `harbor` in both its folders,
/// not those of the working folders that share them, and not a helper agent's below them.
#[test]
fn the_survey_counts_exactly_the_logs_a_record_is_given() {
    let bench = Bench::new();
    let survey = answer(&bench.about("survey", &bench.root, &[]).output().unwrap());
    let (logs, inner) = (bench.logs(&bench.root), bench.logs(&bench.root.join("я")));
    let given = [
        logs.join("one.jsonl"),
        logs.join("two.jsonl"),
        inner.join("four.jsonl"),
    ];
    let bytes: u64 = given
        .iter()
        .map(|log| std::fs::metadata(log).unwrap().len())
        .sum();
    eprintln!("survey logs: {}", survey["logs"]);
    assert_eq!(
        survey["logs"],
        serde_json::json!({"count": 3, "bytes": bytes})
    );
}
