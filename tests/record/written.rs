//! A record that QtArchitect writes: what it is given, where it goes, how it is noted, and how
//! the survey and the list know it.
use crate::bench::{Bench, WRITTEN, answer};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

/// The events of the progress lines a run passed on.
fn events(stderr: &[u8]) -> Vec<String> {
    let lines = String::from_utf8_lossy(stderr);
    let parsed = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    parsed
        .map(|line| line["event"].as_str().unwrap().to_owned())
        .collect()
}

/// QtArchitect is given the project, its file in the records folder, a private context and the
/// owner's choices, in an environment that holds only what it needs; its progress passes
/// through as it comes, and the context gives the survey by groups and the session logs.
#[test]
fn a_record_is_given_the_project_its_context_and_a_clean_environment() {
    let bench = Bench::new();
    bench.fake(&WRITTEN.replace("TITLE", "Гавань"));
    let chosen = [
        "--provider",
        "claude",
        "--model",
        "sonnet",
        "--effort",
        "low",
    ];
    let out = bench.record(
        &bench.root,
        &[&["--sessions"][..], &chosen, &["--fresh"]].concat(),
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(events(&out.stderr), ["start", "agent", "written"]);
    let done = answer(&out);
    let file = PathBuf::from(done["file"].as_str().unwrap());
    assert_eq!(file.parent(), Some(bench.records().as_path()));
    // The result names the record where it lies, not the draft QtArchitect wrote.
    assert_eq!(done["out"], done["file"]);
    let args: Vec<String> = bench.seen("args").lines().map(str::to_owned).collect();
    let (draft, context) = (&args[3], &args[5]);
    let tmp = bench.path("tmp");
    assert!(context.starts_with(tmp.to_str().unwrap()) && context.ends_with("/context.json"));
    // QtArchitect writes a draft beside the record, which takes the record's name after it.
    let stem = file.file_stem().unwrap().to_str().unwrap();
    let records = bench.records();
    let named = draft.strip_prefix(records.to_str().unwrap()).unwrap();
    assert!(named.starts_with(&format!("/.{stem}.writing-")) && named.ends_with(".md"));
    assert!(!PathBuf::from(draft).exists());
    assert_eq!(
        bench.listed(),
        [file.file_name().unwrap().to_str().unwrap()]
    );
    let root = bench.root.to_str().unwrap();
    let given = [
        &["record", root, "--out", draft, "--context", context][..],
        &chosen,
    ]
    .concat();
    assert_eq!(args, [&given[..], &["--fresh"]].concat());
    assert_eq!(bench.seen("modes"), "700\n600\n");
    bench.tidy();

    let env = bench.seen("env");
    let names: BTreeSet<&str> = env.lines().map(|l| &l[..l.find('=').unwrap()]).collect();
    let needed = ["PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG"];
    let shell = ["PWD", "SHLVL", "_", "OLDPWD"];
    let strange: Vec<&&str> = names
        .iter()
        .filter(|name| !needed.contains(name) && !shell.contains(name))
        .collect();
    assert!(strange.is_empty(), "{strange:?}");
    assert!(needed.iter().all(|name| names.contains(name)), "{names:?}");
    assert!(env.contains(&format!("HOME={}\n", bench.home.display())));

    let context = bench.context();
    assert_eq!(
        (&context["version"], &context["caller"]),
        (&json!(1), &json!("QtClean"))
    );
    let state = &context["state"];
    let named = (
        state["name"].as_str(),
        state["folder"].as_str(),
        state["branch"].as_str(),
    );
    assert_eq!(named, (Some("harbor"), Some("~/Work/harbor"), Some("main")));
    let groups = context["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .any(|g| g["name"] == "rebuild" && g["about"].is_string())
    );
    let modules = groups
        .iter()
        .find(|g| g["place"] == "node_modules")
        .unwrap();
    assert_eq!(
        (&modules["group"], &modules["state"]),
        (&json!("rebuild"), &json!("можно убрать"))
    );
    let outside = context["outside"].as_array().unwrap();
    assert!(
        outside
            .iter()
            .any(|o| o["path"] == "~/Library/Caches/harbor"),
        "{context}"
    );
    assert_eq!(context["archives"], json!([]));
    // The project's own logs of both its folders of logs: not those of `~/Work_harbor` and
    // `~/Work/harbor-я` that lie beside them, and no log of a helper agent below them.
    let (logs, inner) = (bench.logs(&bench.root), bench.logs(&bench.root.join("я")));
    let mut sessions = [
        logs.join("one.jsonl"),
        logs.join("two.jsonl"),
        inner.join("four.jsonl"),
    ];
    sessions.sort();
    let sessions: Vec<Value> = sessions
        .iter()
        .map(|path| json!({ "path": path }))
        .collect();
    assert_eq!(context["sessions"], json!(sessions));

    // Without `--sessions` no log is given and no place agents keep their logs is named, and
    // nothing the owner did not choose is passed.
    let again = bench.record(&bench.root, &[]);
    assert!(again.status.success(), "{again:?}");
    let context = bench.context();
    assert!(context.get("sessions").is_none());
    let text = context.to_string();
    assert!(
        !text.contains(".claude") && !text.contains(".codex"),
        "{text}"
    );
    let args = bench.seen("args");
    let args: Vec<&str> = args.lines().collect();
    assert_eq!((args.len(), args[0], args[2]), (6, "record", "--out"));
    bench.tidy();
}

/// The record is noted and the survey knows it. The same project again on the same day
/// replaces its file and its note; the other `harbor` takes `-2`. The list shows the records
/// newest first, and whether their projects are still in the inventory.
#[test]
fn a_record_is_noted_known_to_the_survey_named_by_its_day_and_listed() {
    let bench = Bench::new();
    bench.fake(&WRITTEN.replace("TITLE", "Гавань"));
    let done = answer(&bench.record(&bench.root, &[]));
    let file = PathBuf::from(done["file"].as_str().unwrap());
    let name = file.file_name().unwrap().to_str().unwrap();
    let day = &name["harbor-".len()..name.len() - ".md".len()];
    assert_eq!(
        (day.len(), &day[4..5], &day[7..8]),
        (10, "-", "-"),
        "{name}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "# Гавань\n");
    assert_eq!(
        (&done["title"], &done["kept"]),
        (&json!("Гавань"), &json!(30))
    );

    let index = fs::read(bench.path("app/records.json")).unwrap();
    let index: Value = serde_json::from_slice(&index).unwrap();
    let note = &index["notes"][0];
    let whose = (
        note["project"].as_str(),
        note["root"].as_str(),
        note["file"].as_str(),
    );
    let id = bench.id(&bench.root);
    assert_eq!(
        whose,
        (Some(id.as_str()), bench.root.to_str(), file.to_str())
    );
    let fields = [
        "title", "state", "cards", "kept", "dropped", "partial", "model", "cost_usd",
    ];
    let noted: Vec<&Value> = fields.iter().map(|key| &note[*key]).collect();
    let said = json!([
        "Гавань",
        "active",
        4,
        30,
        1,
        true,
        "claude-sonnet-5-5",
        0.2045
    ]);
    assert_eq!(json!(noted), said);

    let survey = |extra: &[&str]| bench.about("survey", &bench.root, extra).output().unwrap();
    let mark = json!({"file": file, "at": note["at"], "title": "Гавань", "partial": true});
    assert_eq!(answer(&survey(&[]))["record"], mark);
    let brief = String::from_utf8(survey(&["--brief"]).stdout).unwrap();
    let line = format!("Record of the project: {day}, Гавань, partial.");
    assert!(brief.lines().any(|said| said == line), "{brief}");

    // An answer with `"error": null` and a line after it is still the record written.
    let written = WRITTEN.replace("TITLE", "Гавань снова");
    let written = written.replace("\"partial\":true", "\"partial\":true,\"error\":null");
    bench.fake(&format!("{written}echo 'ready'\n"));
    assert_eq!(
        answer(&bench.record(&bench.root, &[]))["file"],
        done["file"]
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "# Гавань снова\n");
    bench.fake(&WRITTEN.replace("TITLE", "Морская гавань"));
    let second = bench.records().join(format!("harbor-{day}-2.md"));
    assert_eq!(
        answer(&bench.record(&bench.other, &[]))["file"],
        json!(second)
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "# Гавань снова\n");
    bench.tidy();

    // An inventory in which the other `harbor` is gone.
    let report = fs::read(bench.path("app/last.json")).unwrap();
    let mut report: Value = serde_json::from_slice(&report).unwrap();
    let projects = report["projects"].as_array_mut().unwrap();
    projects.retain(|p| p["path"].as_str() != bench.other.to_str());
    let without = bench.path("app/without.json");
    fs::write(&without, report.to_string()).unwrap();
    let list = |extra: &[&str]| {
        let app = bench.app();
        answer(&bench.engine(&[&["records", "--config", &app][..], extra].concat()))
    };
    let listed = list(&["--report", without.to_str().unwrap(), "--scan", &bench.scan]);
    assert_eq!(listed["folder"], json!(bench.records()));
    let records = listed["records"].as_array().unwrap();
    let seen: Vec<Value> = records
        .iter()
        .map(|r| json!([r["name"], r["title"], r["in_inventory"]]))
        .collect();
    let expected = [
        json!(["harbor", "Морская гавань", false]),
        json!(["harbor", "Гавань снова", true]),
    ];
    assert_eq!(seen, expected);
    fs::remove_file(&second).unwrap();
    let listed = list(&[]);
    let records = listed["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert!(records[0]["in_inventory"].is_null());

    // A note another build wrote that this one cannot read: the list says so and changes
    // nothing; the next record keeps the notes that fit and sets the old file aside.
    let index = bench.path("app/records.json");
    let mut notes: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    notes["notes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"file": "/r/x.md", "version": 2}));
    fs::write(&index, notes.to_string()).unwrap();
    let listed = list(&[]);
    let warning = listed["warning"].as_str().unwrap();
    assert!(warning.contains("не прочитано записей: 1"), "{listed}");
    assert_eq!(listed["records"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_to_string(&index).unwrap(), notes.to_string());
    bench.fake(&WRITTEN.replace("TITLE", "Гавань в третий раз"));
    let third = answer(&bench.record(&bench.root, &[]));
    let warning = third["warning"].as_str().unwrap();
    assert!(
        warning.contains("прежний файл сохранён как records.damaged-"),
        "{third}"
    );
    let kept: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    assert_eq!(kept["notes"].as_array().unwrap().len(), 2, "{kept}");

    // Notes of files that are not records in their place are not listed to be opened.
    let mut notes = kept;
    let outside = bench.path("seen/secret.md");
    let text = bench.records().join("harbor.txt");
    for file in [&outside, &text] {
        fs::write(file, "x").unwrap();
        let mut note = notes["notes"][0].clone();
        note["file"] = json!(file);
        note["at"] = json!(4_000_000_000u64);
        notes["notes"].as_array_mut().unwrap().push(note);
    }
    fs::write(&index, notes.to_string()).unwrap();
    let listed = list(&[]);
    let files: Vec<&str> = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    assert!(
        !files.contains(&outside.to_str().unwrap()) && !files.contains(&text.to_str().unwrap())
    );
    assert_eq!(files.len(), 1, "{listed}");
    let warning = listed["warning"].as_str().unwrap();
    assert!(
        warning.contains("не в формате .md: 2; они не показаны"),
        "{warning}"
    );
}
