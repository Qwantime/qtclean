//! Records of projects as the app asks for them: the real binary, two disposable projects named
//! `harbor` under a private home folder with made-up session logs, a real inventory, and a
//! stand-in for QtArchitect that notes what it was given and plays one outcome. No real
//! QtArchitect, agent or model runs.
#![cfg(target_os = "macos")]
mod bench;
mod logs;
mod written;

use bench::{Bench, HANG, WRITTEN, answer, failing};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};

/// A failure is printed as QtArchitect said it, with the owner's sentence and its exit code; a
/// program that ends without an answer is a failure too. Nothing is noted, no file is left.
#[test]
fn a_failure_keeps_qt_architect_s_words_adds_the_owner_s_sentence_and_notes_nothing() {
    let bench = Bench::new();
    for (kind, code, sentence) in [
        ("login", 2, "Войдите в Claude Code: claude /login"),
        ("unusable", 3, "Из ответа модели записка не сложилась"),
        ("input", 1, "QtArchitect не принял задание"),
    ] {
        bench.fake(&failing(kind, code));
        let out = bench.record(&bench.root, &["--sessions"]);
        assert_eq!(out.status.code(), Some(code), "{kind}: {out:?}");
        let failed = answer(&out);
        assert_eq!(failed["error"]["kind"], kind);
        assert_eq!(failed["error"]["message"], format!("Сообщение {kind}"));
        assert_eq!(failed["usage"]["cost_usd"], 0.01);
        let said = failed["said"].as_str().unwrap();
        assert!(said.starts_with(sentence), "{failed}");
    }
    // A crash is a kind of its own, with its code and its last words.
    bench.fake("echo 'thread main panicked at boom' >&2\nexit 101\n");
    let out = bench.record(&bench.root, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let failed = answer(&out);
    assert_eq!(failed["error"]["kind"], "crashed");
    assert_eq!(failed["said"], "QtArchitect завершился, не дав ответа.");
    let message = failed["error"]["message"].as_str().unwrap();
    let both = message.contains("код 101") && message.contains("panicked at boom");
    assert!(both, "{message}");
    bench.untouched();
}

/// QtArchitect says it wrote a file other than the draft it was given: that is no record of
/// QtClean's. Nothing is noted, the draft and the reserved name go, the other file is left.
#[test]
fn a_file_other_than_the_one_asked_for_is_not_taken_for_the_record() {
    let bench = Bench::new();
    let elsewhere = r#"printf '# draft\n' > "$out"
other="$(dirname "$out")/../other.md"
printf '# other\n' > "$other"
printf '{"out":"%s","title":"x","partial":false}\n' "$other"
"#;
    bench.fake(elsewhere);
    let out = bench.record(&bench.root, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let failed = answer(&out);
    assert_eq!(failed["error"]["kind"], "misplaced", "{failed}");
    assert!(
        failed["said"]
            .as_str()
            .unwrap()
            .contains("записка не сохранена")
    );
    bench.untouched();
    assert!(bench.records().parent().unwrap().join("other.md").exists());
}

/// A second run of the same project on the same day that fails after QtArchitect began its
/// draft leaves the record and its note as they were.
#[test]
fn a_failed_run_on_the_same_day_leaves_the_noted_record_as_it_was() {
    let bench = Bench::new();
    bench.fake(&WRITTEN.replace("TITLE", "Гавань"));
    let done = answer(&bench.record(&bench.root, &[]));
    let file = done["file"].as_str().unwrap().to_owned();
    let index = fs::read(bench.path("app/records.json")).unwrap();
    let broken = r#"printf '# half\n' > "$out"
echo '{"error":{"kind":"schema","message":"Ответ не по форме"},"usage":null}'
exit 3
"#;
    bench.fake(broken);
    let out = bench.record(&bench.root, &[]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "# Гавань\n");
    assert_eq!(fs::read(bench.path("app/records.json")).unwrap(), index);
    let name = Path::new(&file).file_name().unwrap().to_str().unwrap();
    assert_eq!(bench.listed(), [name]);
    bench.tidy();
}

/// The owner's stop reaches QtArchitect as SIGTERM, the engine waits for it to end and leaves
/// no record, no note and no context behind.
#[test]
fn a_stop_is_passed_on_as_sigterm_and_leaves_nothing_behind() {
    let bench = Bench::new();
    bench.fake(HANG);
    let mut command = bench.about("record", &bench.root, &[]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut progress = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    while !line.contains("waiting") {
        line.clear();
        let read = progress.read_line(&mut line).unwrap();
        assert!(read > 0, "the run ended before it was stopped");
    }
    let pid = child.id().to_string();
    let kill = Command::new("/bin/kill").args(["-TERM", &pid]).status();
    assert!(kill.unwrap().success());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stopped = answer(&out);
    assert_eq!(stopped["error"]["kind"], "cancelled");
    assert_eq!(stopped["said"], "Запись остановлена, файл не записан.");
    assert_eq!(bench.seen("term"), "term\n");
    bench.untouched();
}

/// The probe says where QtArchitect is and which version, and keeps the program and the folder
/// the owner chose. A record is refused in words when QtArchitect is not found or the records
/// folder lies inside the project, and nothing is made for it.
#[test]
fn the_probe_finds_qt_architect_and_a_record_without_it_is_refused() {
    let bench = Bench::new();
    let fake = bench.fake(&WRITTEN.replace("TITLE", "x"));
    let probe = |extra: &[&str], chosen: Option<&Path>| {
        let app = bench.app();
        let mut command =
            bench.command(&[&["record", "--probe", "--config", &app], extra].concat());
        match chosen {
            Some(path) => command.env("QTCLEAN_ARCHITECT", path),
            None => command.env_remove("QTCLEAN_ARCHITECT"),
        };
        command.output().unwrap()
    };
    let folder = bench.home.join("Documents/QtClean");
    let found = answer(&probe(&[], Some(&fake)));
    let expected = json!({"found": true, "path": fake, "version": "0.3.0", "folder": folder});
    assert_eq!(found, expected);
    let gone = bench.path("bin/gone");
    let missing = answer(&probe(&[], Some(&gone)));
    let expected = json!({"found": false, "path": null, "version": null, "folder": folder});
    assert_eq!(missing, expected);
    // The settings' program, when the environment names none.
    let chosen = answer(&probe(&["--program", fake.to_str().unwrap()], None));
    assert_eq!(
        (&chosen["found"], &chosen["path"]),
        (&json!(true), &json!(fake))
    );
    let text = bench.path("seen/notes.txt");
    fs::write(&text, "x").unwrap();
    let refused = probe(&["--program", text.to_str().unwrap()], None);
    assert!(!refused.status.success() && refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("не программа"));
    // A folder with `..` in it, and a program by a relative path, are refused.
    let back = format!("{}/Work/../Records", bench.home.display());
    let refused = probe(&["--folder", &back], None);
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("без «..»"),
        "{refused:?}"
    );
    let relative = fake.strip_prefix("/").unwrap().to_str().unwrap().to_owned();
    let refused = probe(&["--program", &relative], None);
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("не программа"),
        "{refused:?}"
    );
    let settings = fs::read(bench.path("app/records-settings.json")).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&settings).unwrap();
    assert_eq!(settings, json!({"program": fake}));
    // A script of another name is refused before it runs; a `qt-architect` that answers
    // otherwise is refused after its `--version`, and neither is saved.
    let ran = bench.path("seen/ran");
    let deploy = bench.path("bin/deploy.sh");
    let says = |answer: &str| {
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\necho '{answer}'\n",
            ran.display()
        )
    };
    fs::write(&deploy, says("qt-architect 0.3.0")).unwrap();
    fs::set_permissions(&deploy, fs::Permissions::from_mode(0o755)).unwrap();
    let refused = probe(&["--program", deploy.to_str().unwrap()], None);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        said.contains("программа должна называться qt-architect"),
        "{said}"
    );
    assert!(!ran.exists());
    let impostor = bench.path("bin/other/qt-architect");
    fs::create_dir_all(impostor.parent().unwrap()).unwrap();
    fs::write(&impostor, says("deploy 1.0")).unwrap();
    fs::set_permissions(&impostor, fs::Permissions::from_mode(0o755)).unwrap();
    let refused = probe(&["--program", impostor.to_str().unwrap()], None);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        said.contains("Это не QtArchitect: программа ответила иначе."),
        "{said}"
    );
    assert_eq!(fs::read_to_string(&ran).unwrap(), "--version\n");
    let kept = fs::read(bench.path("app/records-settings.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&kept).unwrap(),
        json!({"program": fake})
    );
    // Nor is it run with a project when the environment names it.
    let mut command = bench.about("record", &bench.root, &[]);
    let out = command
        .env("QTCLEAN_ARCHITECT", &impostor)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("программа ответила иначе"));
    assert_eq!(fs::read_to_string(&ran).unwrap(), "--version\n--version\n");
    // A folder an older build saved with `..` is said, and choosing again is not blocked.
    let saved = json!({"folder": format!("{}/Work/../Records", bench.home.display())});
    fs::write(bench.path("app/records-settings.json"), saved.to_string()).unwrap();
    let warned = answer(&probe(&[], Some(&fake)));
    let warning = warned["warning"].as_str().unwrap();
    assert!(warning.contains("выберите заново"), "{warned}");
    let reset = answer(&probe(&["--folder", ""], Some(&fake)));
    assert!(reset.get("warning").is_none(), "{reset}");

    // The variable names nothing that runs: the refusal says where it points.
    let mut command = bench.about("record", &bench.root, &[]);
    let out = command.env("QTCLEAN_ARCHITECT", &gone).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let said = String::from_utf8_lossy(&out.stderr);
    let pointed = format!("QTCLEAN_ARCHITECT указывает на {}", gone.display());
    assert!(
        said.contains(&pointed) && !said.contains("cargo install"),
        "{said}"
    );
    // A records folder inside the project is refused before it is made.
    let inside = bench.root.join("docs");
    assert!(
        probe(&["--folder", inside.to_str().unwrap()], None)
            .status
            .success()
    );
    let out = bench.record(&bench.root, &[]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("внутри проекта"), "{said}");
    assert!(!inside.exists());
    assert!(!bench.path("seen/args").exists());
    bench.tidy();
}
