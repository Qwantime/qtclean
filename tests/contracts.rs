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
    let key = format!("{:x}", Sha512::digest(body));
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
