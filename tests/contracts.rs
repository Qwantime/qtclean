#![cfg(unix)]
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, UNIX_EPOCH},
};
use tempfile::TempDir;

fn cli(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qtclean"))
        .env("HOME", home)
        .args(args)
        .output()
        .unwrap()
}
fn json_out(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn git(p: &Path, args: &[&str]) {
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(p)
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("source"), "original").unwrap();
    fs::write(dir.join("Cargo.toml"), "[workspace]").unwrap();
    fs::write(dir.join(".gitignore"), "ignored/\ntarget/\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "initial"]);
}
fn text(p: &Path) -> &str {
    p.to_str().unwrap()
}
fn temp() -> (TempDir, PathBuf) {
    let t = TempDir::new().unwrap();
    let p = t.path().canonicalize().unwrap();
    (t, p)
}
#[test]
fn git_classification_uses_registration_history_and_working_files() {
    let (_tmp, home) = temp();
    let workspace = home.join("Work");
    let main = workspace.join("primary");
    repo(&main);
    for name in [
        "clean tree",
        "ignored",
        "ahead",
        "locked",
        "detached",
        "assume",
        "untracked",
        "modified",
        "elsewhere",
    ] {
        let tree = if name == "elsewhere" {
            home.join(name)
        } else {
            workspace.join(name)
        };
        let branch = name.replace(' ', "-");
        if name == "detached" {
            git(&main, &["worktree", "add", "--detach", text(&tree)]);
        } else {
            git(&main, &["worktree", "add", "-b", &branch, text(&tree)]);
        }
        match name {
            "ignored" => {
                fs::create_dir(tree.join("ignored")).unwrap();
                fs::write(tree.join("ignored/private"), "unique").unwrap();
            }
            "locked" => git(&main, &["worktree", "lock", text(&tree)]),
            "ahead" => {
                fs::write(tree.join("source"), "new").unwrap();
                git(&tree, &["commit", "-qam", "unique"]);
            }
            "assume" => {
                git(&tree, &["update-index", "--assume-unchanged", "source"]);
                fs::write(tree.join("source"), "hidden").unwrap();
            }
            "untracked" => fs::write(tree.join("new\nfile"), "unique").unwrap(),
            "modified" => fs::write(tree.join("source"), "other content").unwrap(),
            _ => {}
        }
    }
    let report = json_out(cli(
        &home,
        &["scan", "--workspace-only", "--root", text(&workspace)],
    ));
    let rows: Vec<_> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["group"] == "worktrees")
        .collect();
    assert_eq!(rows.len(), 9);
    for f in rows {
        assert!(f["cleanup"].is_null());
        let path = Path::new(f["path"].as_str().unwrap());
        if path == workspace.join("clean tree") {
            let unknown = f["evidence"].to_string().contains("открыты");
            assert!(f["verdict"] == "review" || (f["verdict"] == "protected" && unknown));
        } else {
            assert_eq!(f["verdict"], "protected", "{f}");
        }
        if path == home.join("elsewhere") {
            assert!(f["bytes"].is_null());
        }
    }
    let clean = workspace.join("clean tree");
    let primary = report["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["path"] == text(&main))
        .unwrap();
    let clean_row = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == text(&clean))
        .unwrap();
    assert!(
        primary["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["finding_id"] == clean_row["id"] && l["relation"] == "worktree")
    );
    if let Some(ticket) = clean_row.get("action") {
        let remove = || cli(&home, &["remove-object", "--ticket", &ticket.to_string()]);
        fs::write(clean.join("unique.txt"), "keep").unwrap();
        assert!(!remove().status.success());
        assert!(clean.join("unique.txt").exists());
        fs::remove_file(clean.join("unique.txt")).unwrap();
        assert!(remove().status.success());
        assert!(!clean.exists());
        git(&main, &["show-ref", "--verify", "refs/heads/clean-tree"]);
    }
    assert_eq!(
        fs::read(workspace.join("ignored/ignored/private")).unwrap(),
        b"unique"
    );
}
#[test]
fn additive_rules_cannot_escape_or_grant_cleanup() {
    let (_tmp, home) = temp();
    let project = home.join("project");
    fs::create_dir_all(project.join("carry-one")).unwrap();
    std::os::unix::fs::symlink("/", project.join("carry-link")).unwrap();
    let rules = home.join("rules.json");
    let mut r = json!({"schema":1,"revision":"test","rules":[{
        "anchor":"project","id":"extra","path":"carry-*","title":"Fixture","group":"workspace","verdict":"rebuildable","reason":"manual"
    }]});
    let usage = || {
        cli(
            &home,
            &[
                "scan",
                "--workspace-only",
                "--rules",
                text(&rules),
                "--root",
                text(&project),
            ],
        )
    };
    fs::write(&rules, r.to_string()).unwrap();
    let report = json_out(usage());
    let list = report["findings"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["verdict"], "review");
    assert!(list[0]["cleanup"].is_null());
    for path in ["../escape", "/etc", "a/*/b", "a/./b", "*", "a\\b"] {
        r["rules"][0]["path"] = json!(path);
        fs::write(&rules, r.to_string()).unwrap();
        assert!(!usage().status.success(), "{path}");
    }
    r["rules"][0]["path"] = json!("anything");
    r["rules"][0]["id"] = json!("cargo-target");
    fs::write(&rules, r.to_string()).unwrap();
    assert!(!usage().status.success());
}
fn aged(path: &Path) {
    fs::File::open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(86400))
        .unwrap();
}
fn cargo_session(unit: &Path, name: &str, age: bool) -> PathBuf {
    let path = unit.join(name);
    fs::create_dir_all(&path).unwrap();
    let lock_name = format!("{}.lock", name.rsplit_once('-').unwrap().0);
    fs::write(unit.join(lock_name), "").unwrap();
    for n in [
        "dep-graph.bin",
        "query-cache.bin",
        "work-products.bin",
        "abc.o",
    ] {
        let f = path.join(n);
        fs::write(&f, "compiler output").unwrap();
        if age {
            aged(&f);
        }
    }
    if age {
        aged(&path);
    }
    path
}
#[test]
fn cargo_keeps_latest_unknown_tracked_symlinked_and_changed_sessions() {
    let (_tmp, home) = temp();
    let project = home.join("source");
    repo(&project);
    let target = project.join("target");
    let unit = target.join("debug/incremental/unit-xyz");
    fs::create_dir_all(&unit).unwrap();
    fs::write(
        target.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .unwrap();
    fs::write(target.join(".rustc_info.json"), "{}").unwrap();
    fs::write(target.join("debug/.cargo-lock"), "").unwrap();
    let old = cargo_session(&unit, "s-aa-bb-cc", true);
    cargo_session(&unit, "s-dd-ee-ff", false);
    let plan = || {
        json_out(cli(
            &home,
            &[
                "plan",
                "--kind",
                "cargo",
                "--path",
                text(&target),
                "--days",
                "3",
            ],
        ))
    };
    let generations = json_out(cli(
        &home,
        &[
            "choices",
            "--kind",
            "cargo",
            "--path",
            text(&target),
            "--days",
            "3",
            "--build-status",
        ],
    ));
    let generations = generations.as_array().unwrap();
    assert!(
        generations
            .iter()
            .any(|g| g["assessment"]["state"] == "current" && g["token"] == "")
    );
    assert!(
        generations
            .iter()
            .any(|g| g["assessment"]["state"] == "superseded"
                && g["token"].as_str().is_some_and(|t| !t.is_empty()))
    );
    let p = plan();
    let rows = p["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["path"], text(&old));
    #[cfg(target_os = "macos")]
    {
        let guard = fs::File::open(target.join("debug/.cargo-lock")).unwrap();
        guard.try_lock().unwrap();
        let blocked = cli(
            &home,
            &[
                "apply",
                "--kind",
                "cargo",
                "--path",
                text(&target),
                "--days",
                "3",
                "--confirm",
                p["token"].as_str().unwrap(),
            ],
        );
        assert!(!blocked.status.success());
        assert!(old.exists());
    }
    let private = old.join("notes.md");
    fs::write(&private, "unique").unwrap();
    aged(&private);
    aged(&old);
    assert!(plan()["entries"].as_array().unwrap().is_empty());
    let apply = cli(
        &home,
        &[
            "apply",
            "--kind",
            "cargo",
            "--path",
            text(&target),
            "--days",
            "3",
            "--confirm",
            p["token"].as_str().unwrap(),
        ],
    );
    assert!(!apply.status.success());
    assert_eq!(fs::read(&private).unwrap(), b"unique");
    fs::remove_file(private).unwrap();
    std::os::unix::fs::symlink(project.join("source"), old.join("abc2.o")).unwrap();
    aged(&old);
    assert!(plan()["entries"].as_array().unwrap().is_empty());
    git(&project, &["add", "-f", "target/.rustc_info.json"]);
    assert!(
        !cli(&home, &["plan", "--kind", "cargo", "--path", text(&target)])
            .status
            .success()
    );
}
#[cfg(target_os = "macos")]
#[test]
fn finder_trash_returns_a_recoverable_receipt_for_a_disposable_fixture() {
    use sha2::{Digest, Sha512};
    let (_tmp, home) = temp();
    let body = text(&home).as_bytes();
    let key = qtclean::model::hex(Sha512::digest(body));
    let root = home.join(".npm/_cacache/content-v2/sha512");
    let bucket = root.join(&key[..2]).join(&key[2..4]);
    fs::create_dir_all(&bucket).unwrap();
    let source = bucket.join(&key[4..]);
    fs::write(&source, body).unwrap();
    aged(&source);
    let preview = json_out(cli(
        &home,
        &["plan", "--kind", "npm", "--path", text(&root)],
    ));
    let done = json_out(cli(
        &home,
        &[
            "apply",
            "--kind",
            "npm",
            "--path",
            text(&root),
            "--confirm",
            preview["token"].as_str().unwrap(),
        ],
    ));
    assert!(done["stopped"].is_null(), "{done}");
    let moved = &done["moved"][0];
    let recycle = Path::new(moved["trash"].as_str().unwrap());
    assert!(!source.exists());
    assert_eq!(fs::read(recycle).unwrap(), body);
    fs::rename(recycle, &source).unwrap();
    assert_eq!(fs::read(source).unwrap(), body);
}

#[test]
#[cfg(target_os = "macos")]
fn manual_choice_recycles_only_its_own_pack_and_rechecks() {
    let (_t, home) = temp();
    let project = home.join("web");
    repo(&project);
    fs::write(project.join(".gitignore"), ".next/\n").unwrap();
    fs::write(project.join("package.json"), "{}").unwrap();
    let root = project.join(".next");
    let dir = root.join("cache/webpack/client-production");
    fs::create_dir_all(&dir).unwrap();
    for name in ["0.pack", "1.pack", "owner.json"] {
        fs::write(dir.join(name), name).unwrap();
        aged(&dir.join(name));
    }
    let base = ["--kind", "webpack", "--path", text(&root), "--days", "1"];
    let choices = json_out(cli(&home, &[&["choices"][..], &base].concat()));
    assert_eq!(choices.as_array().unwrap().len(), 2);
    let pick = &choices[0];
    let path = Path::new(pick["path"].as_str().unwrap());
    let act = |p: &Value, t: &str| {
        cli(
            &home,
            &[
                &["recycle"][..],
                &base,
                &["--item", p["path"].as_str().unwrap(), "--confirm", t],
            ]
            .concat(),
        )
    };
    let token = pick["token"].as_str().unwrap();
    assert!(!act(&choices[1], token).status.success());
    let result = json_out(act(pick, token));
    let moved = &result["moved"][0];
    assert_eq!(moved["source"], pick["path"]);
    assert!(!path.exists());
    assert!(Path::new(choices[1]["path"].as_str().unwrap()).exists());
    assert!(dir.join("owner.json").exists());
    fs::rename(moved["trash"].as_str().unwrap(), path).unwrap();
    fs::write(path, "edited").unwrap();
    assert!(!act(pick, token).status.success());
    let rotated = dir.join("index.pack.old");
    let replacement = dir.join("index.pack");
    fs::write(&rotated, "older").unwrap();
    aged(&rotated);
    fs::write(&replacement, "newer").unwrap();
    let generations = json_out(cli(
        &home,
        &[&["choices", "--build-status"][..], &base].concat(),
    ));
    let previous = generations
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == text(&rotated))
        .unwrap();
    assert_eq!(previous["assessment"]["state"], "superseded");
    fs::remove_file(&replacement).unwrap();
    assert!(
        !act(previous, previous["token"].as_str().unwrap())
            .status
            .success()
    );
    assert!(rotated.is_file());
}
#[test]
fn session_and_mcp_proposals_preserve_the_evidence_boundary() {
    use std::io::Write;
    use std::process::Stdio;
    let (_t, home) = temp();
    let project = home.join("Work/app");
    repo(&project);
    let codex = home.join(".codex");
    let logs = codex.join("sessions/2025/02/01");
    fs::create_dir_all(&logs).unwrap();
    let log = logs.join("rollout-test-0001.jsonl");
    fs::write(&log, "PRIVATE CONTENT").unwrap();
    let sql = format!(
        "create table threads(id,cwd,rollout_path,updated_at,archived); insert into threads values('test-0001','{}','{}',123,0);",
        project.display(),
        log.display()
    );
    assert!(
        Command::new("sqlite3")
            .arg(codex.join("state_5.sqlite"))
            .arg(sql)
            .status()
            .unwrap()
            .success()
    );
    let report = json_out(cli(
        &home,
        &["scan", "--root", text(&project), "--no-docker"],
    ));
    assert!(!report.to_string().contains("PRIVATE CONTENT"));
    let owner = &report["projects"][0];
    let session = &owner["sessions"][0];
    assert_eq!(session["cwd"], text(&project));
    let fid = &session["related"][0];
    assert!(!fid.is_null());
    fs::write(home.join("last.json"), report.to_string()).unwrap();
    let call = |id: u8, name: &str, arguments: Value| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}});
    let mut child = Command::new(env!("CARGO_BIN_EXE_qtclean"))
        .args(["mcp", "--report-dir", text(&home)])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let note = json!({"id":fid,"text":"Keep session history","project_id":owner["id"],"session_id":session["id"]});
    for r in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
        call(2, "project", json!({"id":owner["id"]})),
        call(
            3,
            "propose_review",
            json!({"scan_id":report["scan_id"],"notes":[note]}),
        ),
        call(
            4,
            "propose_review",
            json!({"scan_id":"stale","notes":[note]}),
        ),
        call(5, "remove", json!({})),
    ] {
        writeln!(input, "{r}").unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    assert!(!replies[1].to_string().contains(text(&home)));
    assert_eq!(replies[2]["result"]["isError"], false);
    assert_eq!(replies[3]["result"]["isError"], true);
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(fs::read_dir(home.join("Proposals")).unwrap().count(), 1);
    assert!(log.exists());
}

#[test]
fn inline_dependency_preview_matches_the_selectable_rows_in_the_full_inventory() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha512};
    let (_tmp, home) = temp();
    let project = home.join("web");
    repo(&project);
    fs::write(project.join("package.json"), "{}").unwrap();
    fs::write(project.join(".gitignore"), "node_modules/\n").unwrap();
    let root = project.join("node_modules");
    let bytes = b"local reference";
    let hash = Sha512::digest(bytes);
    let hex = qtclean::model::hex(hash);
    let archive = home
        .join(".npm/_cacache/content-v2/sha512")
        .join(&hex[..2])
        .join(&hex[2..4]);
    fs::create_dir_all(&archive).unwrap();
    fs::write(archive.join(&hex[4..]), bytes).unwrap();
    for name in ["@scope/installed", "without-archive"] {
        let package = root.join(name);
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("package.json"), "{}").unwrap();
        aged(&package);
    }
    let lock = json!({"packages":{"node_modules/@scope/installed":{"version":"1.0.0","integrity":format!("sha512-{}",STANDARD.encode(hash))}}});
    fs::write(project.join("package-lock.json"), lock.to_string()).unwrap();
    let args = [
        "choices",
        "--kind",
        "dependency",
        "--path",
        text(&root),
        "--days",
        "3",
    ];
    let full = json_out(cli(&home, &args));
    let quick = json_out(cli(&home, &[&args[..], &["--eligible-only"]].concat()));
    let allowed: Vec<_> = full
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["reason"].is_null())
        .cloned()
        .collect();
    assert_eq!(full.as_array().unwrap().len(), 2);
    assert_eq!(allowed.len(), 1);
    assert_eq!(quick, json!(allowed));
}

#[test]
fn project_dependencies_protect_consumed_sources_and_retirement() {
    let (_tmp, home) = temp();
    let workspace = home.join("Work");
    let library = workspace.join("library");
    let client = workspace.join("client");
    repo(&library);
    repo(&client);
    git(
        &library,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    let inspect = || {
        json_out(cli(
            &home,
            &[
                "scan",
                "--root",
                text(&workspace),
                "--workspace-only",
                "--no-docker",
            ],
        ))
    };
    let report = inspect();
    let report_path = home.join("snapshot.json");
    fs::write(&report_path, serde_json::to_vec(&report).unwrap()).unwrap();
    let p = report["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["path"] == text(&library))
        .unwrap();
    let scan = report["scan_id"].as_str().unwrap();
    let id = p["id"].as_str().unwrap();
    let preview = || {
        json_out(cli(
            &home,
            &[
                "project-root",
                "--report",
                text(&report_path),
                "--scan",
                scan,
                "--project",
                id,
            ],
        ))
    };
    let before = preview();
    assert!(before["token"].is_string(), "{before}");
    fs::write(
        client.join("package.json"),
        r#"{"dependencies":{"lib":"file:../library"}}"#,
    )
    .unwrap();
    assert!(preview()["token"].is_null());
    let apply = cli(
        &home,
        &[
            "recycle-project",
            "--report",
            text(&report_path),
            "--scan",
            scan,
            "--project",
            id,
            "--confirm",
            before["token"].as_str().unwrap(),
        ],
    );
    assert!(!apply.status.success());
    assert!(library.join("source").is_file());
    let linked = inspect();
    let hit = linked["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["rule"] == "local-library")
        .unwrap();
    assert_eq!(hit["path"], text(&library));
    assert_eq!(
        linked["projects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["finding_id"] == hit["id"]))
            .count(),
        2
    );
    fs::write(client.join("package.json"), "{}").unwrap();
    fs::write(
        client.join("Cargo.toml"),
        "[dependencies]\nlib={path='../library'}\n",
    )
    .unwrap();
    assert!(preview()["token"].is_null());
    // A manifest that does not parse and mentions nothing of the folder does not refuse; one
    // whose text mentions it does, though nothing proves a dependency.
    fs::write(client.join("Cargo.toml"), "[workspace]").unwrap();
    fs::write(client.join("package.json"), "{\"name\": 'client'}").unwrap();
    assert!(preview()["token"].is_string());
    let compose = client.join("compose.yaml");
    fs::write(
        &compose,
        "services:\n  web:\n    volumes:\n      - ../library:/srv\n",
    )
    .unwrap();
    let refused = preview();
    assert!(refused["token"].is_null(), "{refused}");
    let reason = format!(
        "В {} упоминается путь к этой папке: «../library».",
        text(&compose)
    );
    assert_eq!(refused["reason"], reason.as_str(), "{refused}");
    fs::remove_file(&compose).unwrap();
    fs::write(client.join("package.json"), "{}").unwrap();
    #[cfg(target_os = "macos")]
    {
        fs::write(client.join("Cargo.toml"), "[workspace]").unwrap();
        let ready = preview();
        let outcome = json_out(cli(
            &home,
            &[
                "recycle-project",
                "--report",
                text(&report_path),
                "--scan",
                scan,
                "--project",
                id,
                "--confirm",
                ready["token"].as_str().unwrap(),
            ],
        ));
        assert!(!library.exists());
        fs::rename(outcome["moved"][0]["trash"].as_str().unwrap(), &library).unwrap();
        assert_eq!(fs::read(library.join("source")).unwrap(), b"original");
    }
}
#[test]
fn stage_times_go_to_stderr_and_the_report_stays_one_document() {
    let (_tmp, home) = temp();
    let project = home.join("project");
    fs::create_dir_all(project.join("node_modules/pack")).unwrap();
    fs::write(project.join("package.json"), "{}").unwrap();
    let scan = |trace: bool| {
        let mut engine = Command::new(env!("CARGO_BIN_EXE_qtclean"));
        engine.env("HOME", &home).env_remove("QTCLEAN_TRACE");
        if trace {
            engine.env("QTCLEAN_TRACE", "1");
        }
        engine
            .args(["scan", "--no-docker", "--root", text(&project)])
            .output()
            .unwrap()
    };
    let out = scan(true);
    let trace = String::from_utf8(out.stderr.clone()).unwrap();
    for stage in [
        "discovery",
        "activity",
        "worktrees",
        "measuring",
        "linking",
        "sessions",
        "total",
    ] {
        let line = format!("qtclean trace: {stage} ");
        assert!(
            trace
                .lines()
                .any(|l| l.starts_with(&line) && l.ends_with(" ms")),
            "{stage}: {trace}"
        );
    }
    let report = json_out(out);
    assert_eq!(report["findings"][0]["rule"], "node-modules");
    #[cfg(target_os = "macos")]
    {
        let (total, free) = (&report["volume"]["total"], &report["volume"]["free"]);
        assert!(free.as_u64() > Some(0) && total.as_u64() >= free.as_u64());
    }
    assert!(scan(false).stderr.is_empty());
}

/// Fills a folder with `count` small files, five hundred to a directory.
#[cfg(target_os = "macos")]
fn files(folder: &Path, count: usize) {
    for n in 0..count {
        let place = folder.join(format!("d{}", n / 500));
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join(format!("f{n}")), [1; 100]).unwrap();
    }
}
/// After many files were made and removed, inside a folder the memory holds and in one no
/// finding covers, a scan with the memory reports every finding as a scan without it does, and
/// one of them recalls what did not change. Nothing waits a set time: the scans are repeated
/// until the journal has answered one of them. The journal is macOS's own: on another system
/// a scan with the memory measures everything and recalls nothing.
#[cfg(target_os = "macos")]
#[test]
fn a_scan_with_memory_after_churn_answers_as_one_without() {
    let (_tmp, home) = temp();
    let work = home.join("Work");
    for name in ["atlas", "harbor"] {
        let root = work.join(name);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("package.json"), "{}").unwrap();
        files(&root.join("node_modules"), 2_000);
    }
    let memory = home.join("memory");
    fs::create_dir_all(&memory).unwrap();
    // What a scan found, with its sizes, and how many groups it recalled.
    let scan = |extra: &[&str]| {
        let mut args = vec!["scan", "--no-docker", "--root", text(&work)];
        args.extend(extra);
        let mut engine = Command::new(env!("CARGO_BIN_EXE_qtclean"));
        engine
            .env("HOME", &home)
            .env("QTCLEAN_TRACE", "1")
            .args(&args);
        let out = engine.output().unwrap();
        let trace = String::from_utf8_lossy(&out.stderr).into_owned();
        let recalled = trace.lines().find_map(|line| {
            let rest = line.strip_prefix("qtclean trace: measuring (")?;
            rest.split(' ').next()?.parse::<usize>().ok()
        });
        let report = json_out(out);
        let findings = report["findings"].as_array().unwrap().iter();
        let measured = findings.map(|f| {
            let size = [&f["path"], &f["bytes"], &f["partial"]].map(Value::clone);
            (f["id"].to_string(), size)
        });
        let measured = measured.collect::<std::collections::BTreeMap<_, _>>();
        (measured, recalled.expect("the trace of the measuring"))
    };
    let remembered = ["--memory", text(&memory)];
    scan(&[&remembered[..], &["--fresh"]].concat());
    // Until the journal has caught up with the making of the fixture, a scan recalls less.
    let caught_up = (0..10).any(|_| scan(&remembered).1 == 2);
    assert!(caught_up, "no scan with the memory recalled both folders");
    let churn = home.join("Library/Caches/churn");
    files(&churn, 20_000);
    fs::remove_dir_all(&churn).unwrap();
    let modules = work.join("atlas/node_modules");
    files(&modules.join("added"), 3_000);
    fs::remove_dir_all(modules.join("d1")).unwrap();
    let (without, _) = scan(&[]);
    assert_eq!(without.len(), 2, "{without:?}");
    let mut recalled = 0;
    // A scan the journal does not answer in time leaves a memory marked after the churn, which
    // the next one answers from at once: ten scans are more than enough.
    for _ in 0..10 {
        let (with, count) = scan(&remembered);
        assert_eq!(with, without);
        recalled = count;
        if recalled > 0 {
            break;
        }
    }
    assert!(recalled > 0, "no scan with the memory recalled a folder");
}

/// A folder that holds only a requirements file or a compose file is no project of the
/// inventory, and the projects of manifests below it stay projects of their own.
#[test]
fn a_folder_of_requirements_or_compose_alone_is_no_project() {
    let (_tmp, home) = temp();
    let work = home.join("Work");
    for (folder, file) in [("tools", "requirements.txt"), ("stack", "compose.yml")] {
        let below = work.join(folder).join("app");
        fs::create_dir_all(&below).unwrap();
        fs::write(work.join(folder).join(file), "x\n").unwrap();
        fs::write(below.join("package.json"), "{}").unwrap();
    }
    let report = json_out(cli(&home, &["scan", "--no-docker", "--root", text(&work)]));
    let projects = report["projects"].as_array().unwrap().iter();
    let mut paths: Vec<&str> = projects.map(|p| p["path"].as_str().unwrap()).collect();
    paths.sort();
    let expected = [work.join("stack/app"), work.join("tools/app")];
    assert_eq!(paths, expected.iter().map(|p| text(p)).collect::<Vec<_>>());
}

/// A requirements file in a `requirements` folder is listed once among the manifests the check
/// before a removal searches, though it is found from that folder and from the one around it.
#[test]
fn a_manifest_is_listed_once() {
    let (_tmp, home) = temp();
    let work = home.join("Work");
    let folder = work.join("app/requirements");
    fs::create_dir_all(&folder).unwrap();
    fs::write(work.join("app/package.json"), "{}").unwrap();
    fs::write(folder.join("requirements.txt"), "x\n").unwrap();
    let report = json_out(cli(&home, &["scan", "--no-docker", "--root", text(&work)]));
    let files = report["sources"]["files"].as_array().unwrap();
    let listed = files
        .iter()
        .filter(|f| f.as_str() == Some(text(&folder.join("requirements.txt"))));
    assert_eq!(listed.count(), 1, "{files:?}");
}
