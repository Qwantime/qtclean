//! The vault against the real restic: a project folder goes in and comes back identical, with
//! and without a password, and every refusal leaves things as they were.
#![cfg(unix)]
mod lab;
use lab::{Lab, pick, project, text, tree};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::PathBuf};

const INSTALL: &str = "Установите restic: brew install restic";
/// Left out of the backup: by a relative path, by a full path, and by a name that restic
/// would read as a set of letters if it were not taken literally.
const EXCLUDED: [&str; 3] = ["node_modules", "target", "src/app/[slug]"];

/// backup → list → status → restore → compare by SHA-256 → verify → forget, on a repository
/// that is already set up with either kind of password.
fn round_trip(lab: &Lab) {
    let source = lab.path("My Project, v2");
    project(&source);
    let mut before: BTreeMap<PathBuf, String> = tree(&source);
    before.retain(|path, _| !EXCLUDED.iter().any(|excluded| path.starts_with(excluded)));
    assert!(before.contains_key(&PathBuf::from("src/app/s/page.tsx")));
    let (target, label) = (source.join("target"), "перед чисткой, 100%");
    let mut backup = vec!["backup", "--project", text(&source), "--label", label];
    backup.extend(["--exclude", EXCLUDED[0], "--exclude", text(&target)]);
    backup.extend(["--exclude", EXCLUDED[2]]);
    let saved = lab.done(&backup);
    assert_eq!(
        pick(&saved, &["project", "helper_image"]),
        json!(["My Project, v2", null])
    );
    assert_eq!(saved["snapshots"].as_array().unwrap().len(), 1);
    // The log compresses, so the repository grows by less than was read.
    assert!(
        saved["bytes"].as_u64() > saved["stored_bytes"].as_u64(),
        "{saved}"
    );
    assert!(saved["stored_bytes"].as_u64() > Some(0), "{saved}");
    let id = saved["snapshots"][0]["id"].as_str().unwrap();

    let listed = lab.done(&["snapshots", "--project", "My Project, v2"]);
    let row = &listed[0];
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(
        pick(row, &["id", "short_id", "kind"]),
        json!([id, &id[..8], "project"])
    );
    assert_eq!(
        pick(row, &["label", "paths"]),
        json!([label, [text(&source)]])
    );
    assert_eq!(
        pick(row, &["files", "bytes"]),
        pick(&saved, &["files", "bytes"])
    );
    assert_eq!(
        lab.done(&["snapshots", "--project", "My Project"]),
        json!([])
    );

    let status = lab.done(&["status"]);
    assert_eq!(
        pick(&status, &["reachable", "snapshots", "problem"]),
        json!([true, 1, null])
    );
    assert_eq!(status["last_snapshot"], row["time"]);
    assert!(
        status["stored_bytes"].as_u64() < status["unique_bytes"].as_u64(),
        "{status}"
    );

    // Into a new folder, by a short id. A folder that holds anything is refused.
    let out = lab.path("restored/deeper");
    let restored = lab.done(&["restore", "--snapshot", &id[..8], "--target", text(&out)]);
    assert_eq!(
        pick(&restored, &["verified", "bytes"]),
        json!([true, saved["bytes"]])
    );
    assert_eq!(tree(&out), before);
    for place in [&["--target", text(&out)][..], &["--original"]] {
        let refusal = lab.refused(&[&["restore", "--snapshot", id][..], place].concat(), "");
        assert!(refusal.contains("не пуста"), "{refusal}");
    }
    assert_eq!(tree(&out), before);
    // Back to where it was, once the project is gone.
    fs::remove_dir_all(&source).unwrap();
    let back = lab.done(&["restore", "--snapshot", id, "--original"]);
    assert_eq!(back["target"], json!(text(&source)));
    assert_eq!(tree(&source), before);

    let files = before
        .values()
        .filter(|what| *what != "folder" && !what.starts_with("link"));
    let checked = lab.done(&["verify", "--snapshot", id, "--full"]);
    assert_eq!(pick(&checked, &["checked", "errors"]), json!(["data", 0]));
    assert_eq!(checked["snapshot"]["files"], json!(files.count()));
    assert_eq!(checked["snapshot"]["bytes"], status["logical_bytes"]);
    assert_eq!(lab.done(&["verify"])["checked"], "structure");

    // Forgetting one snapshot leaves the other with everything it needs.
    let second = lab.done(&backup);
    let second = second["snapshots"][0]["id"].as_str().unwrap();
    let unknown = lab.refused(&["forget", "--snapshot", "0123456789abcdef"], "");
    assert!(unknown.contains("не найден"), "{unknown}");
    assert!(lab.done(&["forget", "--snapshot", id])["freed_bytes"].is_u64());
    assert_eq!(pick(&lab.done(&["snapshots"])[0], &["id"]), json!([second]));
    let whole = lab.done(&["verify", "--snapshot", second, "--full"]);
    assert_eq!(whole["snapshot"]["bytes"], checked["snapshot"]["bytes"]);
    let again = lab.path("restored again");
    lab.done(&["restore", "--snapshot", second, "--target", text(&again)]);
    assert_eq!(tree(&again), before);
    // With the last snapshot gone the data goes too.
    let forgotten = lab.done(&["forget", "--snapshot", second]);
    assert!(forgotten["freed_bytes"].as_u64() > saved["stored_bytes"].as_u64());
    assert_eq!(lab.done(&["snapshots"]), json!([]));
}

#[test]
fn a_project_goes_into_the_vault_and_comes_back_identical() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    assert_eq!(lab.done(&["status"])["configured"], false);
    let repo = lab.setup();
    // An empty repository answers with zeros. Should restic fail to answer, its words are in
    // `problem`, and the failure says them.
    let status = lab.done(&["status"]);
    assert_eq!(
        pick(&status, &["snapshots", "stored_bytes"]),
        json!([0, 0]),
        "{status}"
    );
    let again = [
        "setup",
        "--repo",
        &repo,
        "--password",
        "none",
        "--compression",
        "max",
    ];
    assert_eq!(
        pick(&lab.done(&again), &["created", "compression"]),
        json!([false, "max"])
    );
    round_trip(&lab);
}

#[test]
fn the_same_round_trip_with_a_password_from_the_keychain() {
    let Some((lab, restic)) = Lab::with_restic().filter(|_| cfg!(target_os = "macos")) else {
        return;
    };
    // The repository string is the keychain account and a word of restic's password command.
    let (password, repo) = (
        "correct horse \"battery\" 42",
        lab.path("My Backups/it's архив"),
    );
    let setup = ["setup", "--repo", text(&repo), "--password", "keychain"];
    let short = lab.refused(&setup, "elevenchars\n");
    assert!(short.contains("не короче 12 символов"), "{short}");
    assert!(!repo.exists() && !lab.path("app").exists() && !lab.keychain_items());

    // Neither the password nor its hexadecimal spelling shows up anywhere.
    let typed = format!("{password}\n");
    let made = lab.run(&setup, &typed);
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let settings = fs::read(lab.path("app/vault.json")).unwrap();
    for shown in [made.stdout, made.stderr, settings] {
        let shown = String::from_utf8(shown).unwrap();
        assert!(
            !shown.contains("horse") && !shown.contains("686f727365"),
            "{shown}"
        );
    }
    // The keychain holds it, and the repository opens by hand with exactly what was typed.
    assert!(lab.keychain_items());
    assert!(lab.by_hand(
        &restic,
        &["--repo", text(&repo), "cat", "config"],
        typed.as_bytes()
    ));

    // A wrong password is refused and the working one stays in the keychain.
    let wrong = lab.refused(&setup, "a-wrong-password\n");
    assert!(wrong.contains("Пароль к хранилищу не подошёл"), "{wrong}");
    let open = lab.refused(&["setup", "--repo", text(&repo), "--password", "none"], "");
    assert!(open.contains("Пароль к хранилищу не подошёл"), "{open}");
    assert_eq!(lab.done(&["status"])["password"], "keychain");
    round_trip(&lab);

    // The repository is away, as on a disk that is not connected, and its password is still
    // kept. A new repository in its place would overwrite that password, so none is created,
    // and the repository opens as before once it is back.
    let away = lab.path("disk not connected");
    fs::rename(&repo, &away).unwrap();
    let orphan = lab.refused(&setup, "another-password-1\n");
    assert!(orphan.contains("Проверьте, подключён ли диск"), "{orphan}");
    assert!(!repo.exists());
    fs::rename(&away, &repo).unwrap();
    assert_eq!(lab.done(&["status"])["reachable"], true);
}

#[test]
fn an_empty_folder_and_empty_files_come_back_too() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    lab.setup();
    // restic leaves zero counts out of what it reports, and that is still a success.
    for (name, entries) in [("bare", 2), ("nothing", 0)] {
        let (source, out) = (lab.path(name), lab.path(&format!("{name} restored")));
        fs::create_dir_all(source.join("sub")).unwrap();
        fs::write(source.join("zero"), "").unwrap();
        if entries == 0 {
            fs::remove_dir(source.join("sub")).unwrap();
            fs::remove_file(source.join("zero")).unwrap();
        }
        let saved = lab.done(&["backup", "--project", text(&source)]);
        let id = saved["snapshots"][0]["id"].as_str().unwrap();
        assert_eq!(pick(&saved, &["files", "bytes"]), json!([entries / 2, 0]));
        let restored = lab.done(&["restore", "--snapshot", id, "--target", text(&out)]);
        let counted = pick(&restored, &["entries", "bytes", "verified"]);
        assert_eq!(counted, json!([entries, 0, true]));
        assert_eq!(tree(&out), tree(&source));
    }
}

#[test]
fn a_refusal_changes_nothing() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let source = lab.path("shop");
    project(&source);
    let unset = lab.refused(&["backup", "--project", text(&source)], "");
    assert!(unset.contains("Хранилище не настроено"), "{unset}");
    // A repository is not created by a relative path or inside a folder that holds files.
    for (place, reason) in [
        ("Backups/relative", "полный путь"),
        ("sftp:host:/srv/restic", "полный путь"),
        (text(&source), "не пуста"),
    ] {
        let refusal = lab.refused(&["setup", "--repo", place, "--password", "none"], "");
        assert!(refusal.contains(reason), "{refusal}");
    }
    assert!(!lab.path("app").exists() && !source.join("config").exists());
    lab.setup();

    let backup = ["backup", "--project", text(&source)];
    for (extra, reason) in [
        (["--volume", "../etc"], "не имя тома Docker"),
        (["--exclude", "../outside"], "вне папки проекта"),
        (["--label", "two\nlines"], "Подпись снимка"),
    ] {
        let refusal = lab.refused(&[&backup[..], &extra[..]].concat(), "");
        assert!(refusal.contains(reason), "{refusal}");
    }
    let missing = lab.refused(&["backup", "--project", text(&lab.path("nowhere"))], "");
    assert!(missing.contains("недоступна"), "{missing}");
    // `latest` and an option are not snapshot ids.
    for id in [
        "--snapshot=latest",
        "--snapshot=--prune",
        "--snapshot=ABCDEF0123",
    ] {
        for command in [
            &["forget", id][..],
            &["verify", id],
            &["restore", id, "--original"],
        ] {
            let refusal = lab.refused(command, "");
            assert!(refusal.contains("не похоже на идентификатор"), "{refusal}");
        }
    }
    assert_eq!(lab.done(&["snapshots"]), json!([]));

    // A file restic cannot read makes the backup fail, and the message names the snapshot
    // that was saved without it. Root reads every file, so there is nothing to check then.
    if unsafe { libc::getuid() } == 0 {
        return;
    }
    fs::set_permissions(source.join("empty"), fs::Permissions::from_mode(0o000)).unwrap();
    let partial = lab.refused(&backup, "");
    let listed = lab.done(&["snapshots"]);
    assert!(
        partial.contains("неполон") && partial.contains("permission denied"),
        "{partial}"
    );
    assert!(
        partial.contains(listed[0]["short_id"].as_str().unwrap()),
        "{partial}"
    );
}

#[test]
fn a_missing_restic_comes_with_the_instruction_to_install_it() {
    let lab = Lab::new();
    let alone = |args: &[&str]| {
        let mut command = lab.tool(env!("CARGO_BIN_EXE_qtclean"));
        command
            .arg("vault")
            .args(args)
            .arg("--config")
            .arg(lab.path("app"));
        command
            .env("PATH", lab.path("no tools here"))
            .output()
            .unwrap()
    };
    let status: Value = serde_json::from_slice(&alone(&["status"]).stdout).unwrap();
    if status["restic"]["found"] == true {
        // macOS looks in the standard install folders whatever PATH says.
        eprintln!("restic установлен: его отсутствие не воспроизвести, проверка пропущена");
        return;
    }
    assert_eq!(
        pick(&status, &["problem", "reachable"]),
        json!([INSTALL, false])
    );
    fs::create_dir_all(lab.path("app")).unwrap();
    let settings = json!({"repo": lab.path("repo"), "password": "none"}).to_string();
    fs::write(lab.path("app/vault.json"), settings).unwrap();
    for command in [
        &["snapshots"][..],
        &["verify"],
        &["backup", "--project", "/tmp"],
    ] {
        let out = alone(command);
        assert!(!out.status.success() && out.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), INSTALL);
    }
}
