//! Trimming a project as the app asks for it: the real binary, a disposable project with real
//! Git and linked checkouts under a private home folder, the real Finder Trash and, where it is
//! installed, the real restic. Whatever a run moves to the Trash is deleted from there again.
#![cfg(target_os = "macos")]
mod lab;
use lab::{Lab, pick, project, text, tree};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::Duration,
};

const ENGINE: &str = env!("CARGO_BIN_EXE_qtclean");

/// What a run put into the Finder Trash. Dropping it deletes exactly those items.
#[derive(Default)]
struct Trashed(Vec<PathBuf>);
impl Trashed {
    fn take(&mut self, receipt: &Value) {
        let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
        let places = moved.iter().filter_map(|m| m["trash"].as_str());
        self.0.extend(places.map(PathBuf::from));
    }
}
impl Drop for Trashed {
    fn drop(&mut self) {
        for item in &self.0 {
            let in_trash = |part: std::path::Component| {
                [".Trash", ".Trashes"].contains(&part.as_os_str().to_str().unwrap_or(""))
            };
            if !item.components().any(in_trash) {
                eprintln!("не в Корзине, оставлено как есть: {}", item.display());
            } else if item.is_dir() {
                let _ = fs::remove_dir_all(item);
            } else {
                let _ = fs::remove_file(item);
            }
        }
    }
}

/// `harbor` under a private home folder: the lab's project with ignored dependencies, build
/// output and backups, a tracked coverage report, a setting, new work, a session log, a
/// leftover named after it, and three linked checkouts: clean, with a draft, and locked.
struct Bench {
    lab: Lab,
    home: PathBuf,
    root: PathBuf,
    scan: String,
    id: String,
}
impl Bench {
    fn new(lab: Lab) -> Self {
        let home = lab.path("home");
        let root = home.join("Work/harbor");
        project(&root);
        let mut bench = Self {
            lab,
            home,
            root,
            scan: String::new(),
            id: String::new(),
        };
        for (name, content) in [
            ("package.json", "{\"name\": \"harbor\"}"),
            (
                ".gitignore",
                "node_modules/\ntarget/\noutput/\n.env\nbackups/\n",
            ),
            ("coverage/index.html", "<p>report</p>"),
            ("output/run.log", "started"),
            ("output/a/b.txt", "result"),
            (".env", "SECRET=1"),
            ("backups/db.sql", "dump"),
        ] {
            bench.file(name, content);
        }
        bench.git(&["init", "-q", "-b", "main"]);
        bench.git(&["add", "-A"]);
        bench.git(&["commit", "-q", "-m", "one"]);
        bench.file("notes.md", "new work");
        for branch in ["clean", "wip", "frozen"] {
            let place = format!("../harbor-{branch}");
            bench.git(&["worktree", "add", "-q", "-b", branch, &place]);
        }
        fs::write(bench.checkout("wip").join("draft.txt"), "unsaved").unwrap();
        bench.git(&["worktree", "lock", "../harbor-frozen"]);
        let spelled: String = text(&bench.root)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let sessions = bench.home.join(".claude/projects").join(spelled);
        fs::create_dir_all(&sessions).unwrap();
        let log = json!({"type": "user", "cwd": bench.root, "message": "x"});
        fs::write(sessions.join("one.jsonl"), format!("{log}\n")).unwrap();
        let leftover = bench.home.join("Library/Caches/harbor");
        fs::create_dir_all(&leftover).unwrap();
        fs::write(leftover.join("cache.bin"), vec![3; 9_000]).unwrap();
        fs::create_dir_all(bench.lab.path("app")).unwrap();
        bench.scan();
        bench
    }
    fn file(&self, name: &str, content: &str) {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fn checkout(&self, branch: &str) -> PathBuf {
        self.home.join(format!("Work/harbor-{branch}"))
    }
    fn git(&self, args: &[&str]) -> String {
        let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let mut git = Command::new("git");
        git.args(author).args(args).current_dir(&self.root);
        git.env("HOME", &self.home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        let out = git.output().unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    /// The engine with the private home folder, fed `input` on stdin.
    fn engine(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.lab.tool(ENGINE);
        command.args(args).env("HOME", &self.home);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn scan(&mut self) {
        let work = self.home.join("Work");
        let out = self.engine(&["scan", "--root", text(&work), "--no-docker"], "");
        assert!(out.status.success(), "{out:?}");
        fs::write(self.lab.path("app/last.json"), &out.stdout).unwrap();
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let projects = report["projects"].as_array().unwrap();
        let ours = |p: &&Value| p["path"].as_str() == Some(text(&self.root));
        let id = projects.iter().find(ours).expect("the project is listed")["id"].clone();
        self.id = id.as_str().unwrap().to_owned();
        self.scan = report["scan_id"].as_str().unwrap().to_owned();
    }
    /// One trim command with the project's flags.
    fn trim(&self, command: &str, extra: &[&str], input: &str) -> Output {
        let (report, app) = (self.lab.path("app/last.json"), self.lab.path("app"));
        let mut args = vec![command, "--report", text(&report), "--scan", &self.scan];
        args.extend(["--project", &self.id, "--config", text(&app)]);
        args.extend(extra);
        self.engine(&args, input)
    }
    fn done(&self, command: &str, extra: &[&str], input: &str) -> Value {
        let out = self.trim(command, extra, input);
        assert!(out.status.success(), "{command}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn group<'a>(survey: &'a Value, id: &str) -> Vec<&'a Value> {
    let groups = survey["groups"].as_array().unwrap();
    let group = groups.iter().find(|group| group["id"] == id);
    group.map_or(vec![], |group| {
        group["rows"].as_array().unwrap().iter().collect()
    })
}
/// The id of the row of this group with this title.
fn row<'a>(survey: &'a Value, id: &str, title: &str) -> &'a Value {
    let rows = group(survey, id);
    let found = rows
        .into_iter()
        .find(|row| row["title"].as_str().unwrap().ends_with(title));
    found.unwrap_or_else(|| panic!("{id}/{title}: {survey}"))
}
fn places(list: &Value, key: &str) -> Vec<String> {
    let items = list.as_array().unwrap().iter();
    items
        .map(|item| item[key].as_str().unwrap().to_owned())
        .collect()
}

/// Git in `dir` with a private home folder, no settings of the owner's, and local submodules.
fn git_in(home: &Path, dir: &Path, args: &[&str]) {
    let settings = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.invalid",
        "-c",
        "protocol.file.allow=always",
    ];
    let mut git = Command::new("git");
    git.args(settings).args(args).current_dir(dir);
    git.env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    let out = git.output().unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// Every project the inventory offers opens: a submodule's Git folder, which Git names as the
/// submodule's main checkout nine levels below the home folder, and a repository in a folder
/// whose name the engine keeps, are no projects of their own.
#[test]
fn every_project_the_scan_offers_is_surveyed() {
    let lab = Lab::new();
    let home = lab.path("home");
    let library = lab.path("library");
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("lib.rs"), "pub fn one() {}").unwrap();
    git_in(&home, &library, &["init", "-q", "-b", "main"]);
    git_in(&home, &library, &["add", "-A"]);
    git_in(&home, &library, &["commit", "-q", "-m", "one"]);
    let root = home.join("Work/a/b/c/d/app");
    let copy = root.join("Backups/old-copy");
    fs::create_dir_all(&copy).unwrap();
    fs::write(root.join("package.json"), "{\"name\": \"app\"}").unwrap();
    fs::write(copy.join("package.json"), "{\"name\": \"copy\"}").unwrap();
    git_in(&home, &copy, &["init", "-q", "-b", "main"]);
    git_in(&home, &root, &["init", "-q", "-b", "main"]);
    git_in(
        &home,
        &root,
        &["submodule", "add", "-q", text(&library), "vendor-lib"],
    );
    git_in(&home, &root, &["add", "package.json"]);
    git_in(&home, &root, &["commit", "-q", "-m", "one"]);
    let app = lab.path("app");
    fs::create_dir_all(&app).unwrap();
    let scan = |args: &[&str]| {
        let mut command = lab.tool(ENGINE);
        command.args(args).env("HOME", &home);
        command.output().unwrap()
    };
    let work = home.join("Work");
    let out = scan(&["scan", "--root", text(&work), "--no-docker"]);
    assert!(out.status.success(), "{out:?}");
    let report = app.join("last.json");
    fs::write(&report, &out.stdout).unwrap();
    let report_value: Value = serde_json::from_slice(&out.stdout).unwrap();
    let projects = report_value["projects"].as_array().unwrap();
    let paths: Vec<&str> = projects
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect();
    assert!(paths.contains(&text(&root)), "{paths:?}");
    assert!(paths.contains(&text(&root.join("vendor-lib"))), "{paths:?}");
    let git_folder = root.join(".git/modules/vendor-lib");
    assert!(!paths.contains(&text(&git_folder)), "{paths:?}");
    assert!(!paths.contains(&text(&copy)), "{paths:?}");
    let id = report_value["scan_id"].as_str().unwrap();
    for project in projects {
        let project = project["id"].as_str().unwrap();
        let args = ["survey", "--report", text(&report), "--scan", id];
        let args = [&args[..], &["--project", project, "--config", text(&app)]].concat();
        let out = scan(&args);
        assert!(out.status.success(), "{project}: {out:?}");
    }
}

/// A repository the inventory does not offer, in a folder whose name the engine keeps, still
/// stands in the way of every removal that would take it: the whole project that holds it and
/// a folder around it are refused, as before the inventory left it out. What was found in it
/// shows on the board of the project that holds it. A submodule's Git folder is kept out of
/// the projects the same way, as a root of its own.
#[test]
fn a_repository_the_inventory_does_not_offer_still_stops_every_removal_that_would_take_it() {
    let lab = Lab::new();
    let home = lab.path("home");
    let tools = home.join("Work/tools");
    let legacy = tools.join("Backups/legacy");
    fs::create_dir_all(legacy.join("node_modules/pad")).unwrap();
    fs::write(tools.join("package.json"), "{\"name\": \"tools\"}").unwrap();
    fs::write(tools.join(".gitignore"), "Backups\n").unwrap();
    fs::write(legacy.join("package.json"), "{\"name\": \"legacy\"}").unwrap();
    fs::write(
        legacy.join("node_modules/pad/index.js"),
        "module.exports = 1",
    )
    .unwrap();
    git_in(&home, &legacy, &["init", "-q", "-b", "main"]);
    git_in(&home, &legacy, &["add", "package.json"]);
    git_in(&home, &legacy, &["commit", "-q", "-m", "only here"]);
    git_in(&home, &tools, &["init", "-q", "-b", "main"]);
    git_in(&home, &tools, &["add", "-A"]);
    git_in(&home, &tools, &["commit", "-q", "-m", "one"]);
    let library = lab.path("library");
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("lib.rs"), "pub fn one() {}").unwrap();
    git_in(&home, &library, &["init", "-q", "-b", "main"]);
    git_in(&home, &library, &["add", "-A"]);
    git_in(&home, &library, &["commit", "-q", "-m", "one"]);
    let holder = home.join("Work/holder");
    fs::create_dir_all(&holder).unwrap();
    git_in(&home, &holder, &["init", "-q", "-b", "main"]);
    let submodule = ["submodule", "add", "-q", text(&library), "vendor-lib"];
    git_in(&home, &holder, &submodule);
    git_in(&home, &holder, &["commit", "-q", "-m", "one"]);
    let app = lab.path("app");
    fs::create_dir_all(&app).unwrap();
    let engine = |args: &[&str]| {
        let mut command = lab.tool(ENGINE);
        command.args(args).env("HOME", &home);
        command.output().unwrap()
    };
    let out = engine(&["scan", "--root", text(&home.join("Work")), "--no-docker"]);
    assert!(out.status.success(), "{out:?}");
    let report = app.join("last.json");
    fs::write(&report, &out.stdout).unwrap();
    let inventory: Value = serde_json::from_slice(&out.stdout).unwrap();
    let projects = inventory["projects"].as_array().unwrap();
    let paths: Vec<&str> = projects
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect();
    assert!(!paths.contains(&text(&legacy)), "{paths:?}");
    let unlisted = inventory["unlisted"]
        .as_array()
        .expect("the roots set aside")
        .iter();
    let unlisted: Vec<&str> = unlisted.map(|root| root.as_str().unwrap()).collect();
    let git_folder = holder.join(".git/modules/vendor-lib");
    assert_eq!(unlisted, [text(&git_folder), text(&legacy)]);
    let scan = inventory["scan_id"].as_str().unwrap();
    let ours = projects.iter().find(|p| p["path"] == text(&tools));
    let id = ours.unwrap()["id"].as_str().unwrap();
    let saved = ["--report", text(&report), "--scan", scan];
    let project = [&saved[..], &["--project", id, "--config", text(&app)]].concat();
    let whole = engine(&[&["whole-plan"], &project[..], &["--keep", "none"]].concat());
    let refused = String::from_utf8_lossy(&whole.stderr);
    assert!(
        !whole.status.success() && refused.contains("содержит другой проект"),
        "{whole:?}"
    );
    let backups = tools.join("Backups");
    for unlock in [&[][..], &["--unlock"]] {
        let args = [
            &["owner-preview"],
            &saved[..],
            &["--path", text(&backups)],
            unlock,
        ]
        .concat();
        let out = engine(&args);
        assert!(out.status.success(), "{out:?}");
        let decision: Value = serde_json::from_slice(&out.stdout).unwrap();
        // Refused, not locked: a folder of a project that holds another one is the owner's to
        // sort out, as when the inventory offered the repository.
        let reason = "Объект вне проверенной области. Запустите проверку для этой папки.";
        let refused = pick(&decision[0], &["reason", "locked", "token"]);
        assert_eq!(refused, json!([reason, false, null]), "{decision}");
    }
    let survey = engine(&[&["survey"], &project[..]].concat());
    assert!(survey.status.success(), "{survey:?}");
    let board: Value = serde_json::from_slice(&survey.stdout).unwrap();
    let modules = legacy.join("node_modules");
    let rows = board["groups"].as_array().unwrap().iter();
    let mut rows = rows.flat_map(|group| group["rows"].as_array().unwrap());
    let row = rows.find(|row| row["path"].as_str() == Some(text(&modules)));
    let row = row.unwrap_or_else(|| panic!("no row of {}: {board}", modules.display()));
    // Not the container's to remove, whatever lock is lifted: held, with a reason of its own.
    let theirs = "Внутри отдельный репозиторий legacy: он не входит в этот проект.";
    assert_eq!(
        pick(row, &["state", "reason"]),
        json!(["held", theirs]),
        "{row}"
    );
    for unlock in [&[][..], &["--unlock"]] {
        let args = [
            &["owner-preview"],
            &saved[..],
            &["--path", text(&modules)],
            unlock,
        ]
        .concat();
        let out = engine(&args);
        assert!(out.status.success(), "{out:?}");
        let decision: Value = serde_json::from_slice(&out.stdout).unwrap();
        let refused = pick(&decision[0], &["reason", "locked", "token"]);
        assert_eq!(refused, json!([theirs, false, null]), "{decision}");
    }
}

/// A brief without what changes by itself between two runs: the free space of the disk and how
/// long ago something happened.
fn steady(brief: &str) -> String {
    let lines = brief.lines().filter(|line| !line.starts_with("Disk: "));
    let words = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        let at = |i: usize| words.get(i).copied().unwrap_or_default();
        let aged =
            |i: usize| ["min", "h", "d"].contains(&at(i + 1)) && at(i + 2).starts_with("ago");
        let words = words.iter().enumerate();
        let words = words.map(|(i, word)| if aged(i) { "#" } else { word });
        words.collect::<Vec<_>>().join(" ")
    };
    lines.map(words).collect::<Vec<_>>().join("\n")
}

/// `survey --both` answers the board and the model from one look: first the survey's line,
/// exactly as `survey` prints it, then the brief of the same look.
#[test]
fn both_prints_the_survey_and_then_the_brief_of_the_same_look() {
    let bench = Bench::new(Lab::new());
    let both = bench.trim("survey", &["--both", "--tails"], "");
    assert!(both.status.success(), "{both:?}");
    let both = String::from_utf8(both.stdout).unwrap();
    let lines: Vec<&str> = both.lines().collect();
    assert_eq!(lines.len(), 2, "{both}");
    let survey = bench.trim("survey", &["--tails"], "");
    assert_eq!(format!("{}\n", lines[0]).into_bytes(), survey.stdout);
    let brief: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(brief.as_object().map(|o| o.len()), Some(1), "{brief}");
    let alone = bench.trim("survey", &["--brief", "--tails"], "");
    let alone = String::from_utf8(alone.stdout).unwrap();
    assert_eq!(steady(brief["brief"].as_str().unwrap()), steady(&alone));
}

/// survey → plan → a stale confirmation that changes nothing → plan → one confirmation. A
/// checkout goes through Git, one with a draft to the Trash with its branch kept, the locked one
/// stays; the folder a process works in and the tracked report stay with their reasons.
#[test]
fn the_board_s_choice_is_planned_confirmed_and_carried_out() {
    let bench = Bench::new(Lab::new());
    let mut trashed = Trashed::default();
    let started = std::time::Instant::now();
    let survey = bench.done("survey", &["--tails"], "");
    eprintln!(
        "survey of the fixture took {:?}: {survey}",
        started.elapsed()
    );
    let ids: Vec<&str> = survey["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "rebuild",
            "worktrees",
            "history",
            "agents",
            "backups",
            "local",
            "tails"
        ]
    );
    let state = |g: &str, t: &str| row(&survey, g, t)["state"].as_str().unwrap().to_owned();
    assert_eq!(
        [
            state("rebuild", "зависимости"),
            state("rebuild", "результаты сборки")
        ],
        ["free", "free"]
    );
    assert_eq!(state("rebuild", "Покрытие тестами"), "held");
    let checkouts =
        ["harbor-clean", "harbor-wip", "harbor-frozen"].map(|name| state("worktrees", name));
    assert_eq!(checkouts, ["free", "locked", "held"]);
    assert_eq!(group(&survey, "agents")[0]["state"], "locked");
    assert_eq!(state("backups", "Резервные копии"), "locked");
    assert_eq!(state("local", "output"), "free");
    let tail = row(&survey, "tails", "Library/Caches/harbor");
    assert_eq!(tail["state"], "locked");
    assert!(
        tail["reason"]
            .as_str()
            .unwrap()
            .contains("Совпало только имя")
    );
    assert_eq!(
        pick(&survey["stays"], &["untracked", "settings"]),
        json!([["notes.md"], [".env"]])
    );
    assert_eq!(survey["git"]["changed"], 0);

    // The folder `output` unfolds into its children.
    let output = row(&survey, "local", "output")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inside = bench.done("survey", &["--inside", &output], "");
    eprintln!("survey --inside: {inside}");
    let mut children = places(&inside["rows"], "title");
    children.sort();
    assert_eq!(children, ["output/a", "output/run.log"]);

    // A process works in `output`: from now on it is held.
    let mut worker = Command::new("/bin/sleep");
    let mut worker = worker
        .arg("60")
        .current_dir(bench.root.join("output/a"))
        .spawn()
        .unwrap();
    let id = |g: &str, t: &str| row(&survey, g, t)["id"].clone();
    let cut = [
        id("rebuild", "зависимости"),
        id("rebuild", "Покрытие тестами"),
        id("worktrees", "harbor-clean"),
        id("worktrees", "harbor-wip"),
        id("worktrees", "harbor-frozen"),
        id("backups", "Резервные копии"),
        id("local", "output"),
        group(&survey, "agents")[0]["id"].clone(),
    ];
    // The draft's checkout and the backups go on the owner's word on those very rows; the
    // session log is ticked without it and stays locked.
    let unlock = [
        id("worktrees", "harbor-wip"),
        id("backups", "Резервные копии"),
    ];
    let choice = json!({"cut": cut, "unlock": unlock, "snapshot": false}).to_string();
    let plan = bench.done("trim-plan", &[], &choice);
    eprintln!("trim-plan: {plan}");
    let steps = places(&plan["steps"], "path");
    let (modules, backups) = (bench.root.join("node_modules"), bench.root.join("backups"));
    let (clean, wip) = (bench.checkout("clean"), bench.checkout("wip"));
    let expected = [&clean, &wip, &modules, &backups].map(|path| text(path).to_owned());
    assert_eq!(steps, expected, "{plan}");
    let mut kept = places(&plan["stays"], "name");
    kept.sort();
    let frozen = bench.checkout("frozen");
    let log = group(&survey, "agents")[0]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let held = [
        &bench.root.join("coverage"),
        &bench.root.join("output"),
        &frozen,
    ];
    let mut held: Vec<String> = held.map(|path| text(path).to_owned()).into();
    held.push(log);
    held.sort();
    assert_eq!(kept, held);
    let stays = plan["stays"].as_array().unwrap();
    let locked = stays
        .iter()
        .find(|stay| stay["kind"] == "session_log")
        .unwrap();
    assert_eq!(
        locked["reason"],
        "Защищённые данные. Снимите замок, если решили убрать объект."
    );
    let token = plan["token"].as_str().unwrap().to_owned();
    assert!(plan["frees"].as_u64() > Some(0));

    // Something changes after the plan: the old confirmation changes nothing at all.
    let before = tree(&bench.root);
    bench.file("node_modules/late.js", "added after the plan");
    let changed = tree(&bench.root);
    let stale = bench.trim("trim-apply", &["--confirm", &token], &choice);
    let why = String::from_utf8_lossy(&stale.stderr).into_owned();
    assert!(!stale.status.success() && stale.stdout.is_empty(), "{why}");
    assert!(why.contains("изменился после показа плана"), "{why}");
    assert_eq!(tree(&bench.root), changed);
    assert!(clean.is_dir() && wip.join("draft.txt").is_file());
    assert_ne!(before, changed);

    let plan = bench.done("trim-plan", &[], &choice);
    let token = plan["token"].as_str().unwrap().to_owned();
    let receipt = bench.done("trim-apply", &["--confirm", &token], &choice);
    trashed.take(&receipt);
    let _ = worker.kill();
    let _ = worker.wait();
    eprintln!("receipt: {receipt}");
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    assert_eq!(places(&receipt["removed"], "path"), [text(&clean)]);
    let moved = [&wip, &modules, &backups].map(|path| text(path).to_owned());
    assert_eq!(places(&receipt["moved"], "source"), moved);
    assert_eq!(receipt["kept"], plan["stays"]);
    assert!(receipt["freed"].as_u64() > Some(0));
    assert!(!clean.exists() && !wip.exists() && !modules.exists() && !backups.exists());
    assert!(bench.root.join("output/run.log").is_file() && bench.root.join("coverage").is_dir());
    let records = bench.git(&["worktree", "list", "--porcelain"]);
    assert!(
        records.contains("harbor-frozen") && !records.contains("harbor-wip"),
        "{records}"
    );
    assert!(!records.contains("harbor-clean"));
    assert_eq!(bench.git(&["branch", "--list", "wip"]).trim(), "wip");
    let draft = trashed
        .0
        .iter()
        .find(|place| place.join("draft.txt").is_file());
    assert!(
        draft.is_some(),
        "the draft lies in the Trash: {:?}",
        trashed.0
    );
}

/// Without an archive a snapshot cannot be taken, so the plan is blocked and nothing goes.
#[test]
fn a_snapshot_without_an_archive_blocks_the_plan_and_nothing_changes() {
    let bench = Bench::new(Lab::new());
    let survey = bench.done("survey", &[], "");
    let output = row(&survey, "local", "output")["id"].clone();
    let choice = json!({"cut": [output], "snapshot": true}).to_string();
    let plan = bench.done("trim-plan", &[], &choice);
    assert_eq!(plan["token"], Value::Null);
    assert_eq!(plan["steps"][0]["kind"], "snapshot");
    let reason = plan["blockers"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("Архив не настроен"), "{plan}");
    let before = tree(&bench.root);
    let refused = bench.trim("trim-apply", &["--confirm", &"0".repeat(64)], &choice);
    let why = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        !refused.status.success() && why.contains("Архив не настроен"),
        "{why}"
    );
    assert_eq!(tree(&bench.root), before);
}

/// With an archive the project folder is saved and proven before the first move, without what
/// an install or a build brings back, and the snapshot gives the folder back as it was.
#[test]
fn a_snapshot_is_taken_and_proven_before_the_first_move() {
    let Some((lab, restic)) = Lab::with_restic() else {
        return;
    };
    let repo = lab.setup();
    let bench = Bench::new(lab);
    let mut trashed = Trashed::default();
    let survey = bench.done("survey", &[], "");
    assert_eq!(
        pick(&survey["archive"], &["configured", "reachable", "repo"]),
        json!([true, true, repo])
    );
    let output = row(&survey, "local", "output")["id"].clone();
    let choice = json!({"cut": [output], "snapshot": true}).to_string();
    let plan = bench.done("trim-plan", &[], &choice);
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    let kinds = places(&plan["steps"], "kind");
    assert_eq!(kinds, ["snapshot", "part"]);
    let excluded = places(&plan["archive"]["excluded"], "path");
    let restorable = ["node_modules", "target"].map(|name| text(&bench.root.join(name)).to_owned());
    assert_eq!(excluded, restorable);
    // Without the snapshot it is another plan with another token.
    let bare = json!({"cut": [output], "snapshot": false}).to_string();
    assert_ne!(bench.done("trim-plan", &[], &bare)["token"], plan["token"]);
    let mut before = tree(&bench.root);
    before.retain(|path, _| !path.starts_with("node_modules") && !path.starts_with("target"));

    let token = plan["token"].as_str().unwrap();
    let out = bench.trim("trim-apply", &["--confirm", token], &choice);
    assert!(out.status.success(), "{out:?}");
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    trashed.take(&receipt);
    eprintln!("receipt with a snapshot: {receipt}");
    assert_eq!(receipt["stopped"], Value::Null, "{receipt}");
    // The snapshot's progress, then one line before the step: the snapshot is proven by then.
    let progress = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines: Vec<Value> = progress
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let (step, saving) = lines.split_last().expect("progress");
    assert!(
        saving.iter().all(|line| line["progress"] == "backup"),
        "{progress}"
    );
    let output = bench.root.join("output");
    assert_eq!(
        step,
        &json!({"progress": "step", "index": 1, "of": 1, "kind": "part", "name": null,
            "path": output})
    );
    let ids = receipt["snapshots"].as_array().unwrap().iter();
    let ids: Vec<&str> = ids.map(|id| id.as_str().unwrap()).collect();
    assert_eq!(ids.len(), 1);
    assert_eq!(
        pick(&receipt["verified"][0], &["checked", "errors"]),
        json!(["snapshot", 0])
    );
    assert_eq!(
        places(&receipt["moved"], "source"),
        [text(&bench.root.join("output"))]
    );
    assert!(!bench.root.join("output").exists());

    let listed = bench.lab.done(&["snapshots", "--project", "harbor"]);
    assert_eq!(
        pick(&listed[0], &["id", "label"]),
        json!([ids[0], "перед разбором проекта"])
    );
    // The folder is still there, so the snapshot is not unfolded over it.
    let over = bench
        .lab
        .refused(&["restore", "--snapshot", ids[0], "--original"], "");
    assert!(over.contains("не пуста"), "{over}");
    let copy = bench.lab.path("restored");
    let back = bench
        .lab
        .done(&["restore", "--snapshot", ids[0], "--target", text(&copy)]);
    assert_eq!(back["verified"], true);
    assert_eq!(tree(&copy), before);
    let check = ["--repo", &repo, "--insecure-no-password", "check"];
    assert!(bench.lab.by_hand(&restic, &check, b""));
}

/// How many snapshots the repository holds, by its own files.
fn snapshots(repo: &Path) -> usize {
    fs::read_dir(repo.join("snapshots")).map_or(0, |entries| entries.count())
}

/// The project changes while the snapshot is proven: the look after it disagrees with the
/// plan, and nothing goes although the snapshot is there.
#[test]
fn a_change_during_the_snapshot_stops_the_run_before_anything_goes() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let repo = PathBuf::from(lab.setup());
    let bench = Bench::new(lab);
    let survey = bench.done("survey", &[], "");
    let output = row(&survey, "local", "output")["id"].clone();
    let choice = json!({"cut": [output], "snapshot": true}).to_string();
    let plan = bench.done("trim-plan", &[], &choice);
    let token = plan["token"].as_str().unwrap().to_owned();
    // A file appears in the chosen folder as soon as the archive holds the snapshot. Its
    // proof, which reads all the data back, takes a while after that.
    let late = bench.root.join("output/late.txt");
    let writer = {
        let (late, known) = (late.clone(), snapshots(&repo));
        thread::spawn(move || {
            for _ in 0..6000 {
                if snapshots(&repo) > known {
                    fs::write(&late, "written during the snapshot").unwrap();
                    return true;
                }
                thread::sleep(Duration::from_millis(5));
            }
            false
        })
    };
    let out = bench.trim("trim-apply", &["--confirm", &token], &choice);
    assert!(writer.join().unwrap(), "the snapshot was never written");
    assert!(out.status.success(), "a receipt is an answer: {out:?}");
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    eprintln!("receipt of a run stopped after the snapshot: {receipt}");
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(
        stopped.contains("Пока шёл снимок, проект изменился"),
        "{stopped}"
    );
    assert!(stopped.ends_with("Ничего не удалено."), "{stopped}");
    assert_eq!(receipt["snapshots"].as_array().unwrap().len(), 1);
    assert_eq!(
        pick(&receipt, &["removed", "moved", "freed"]),
        json!([[], [], 0])
    );
    assert!(bench.root.join("output/run.log").is_file() && late.is_file());
}
