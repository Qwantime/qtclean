#![cfg(unix)]
//! The project server as an agent meets it: the real binary over stdio, a real inventory of a
//! disposable project under a private home folder. Nothing here moves anything.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
use tempfile::TempDir;

struct Desk {
    _temp: TempDir,
    home: PathBuf,
    project: PathBuf,
    server: Child,
    requests: ChildStdin,
    replies: BufReader<ChildStdout>,
    sent: u64,
}

fn run(home: &Path, cwd: &Path, program: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{program} {args:?}: {out:?}");
    out.stdout
}

impl Desk {
    fn open(access: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let project = home.join("Work/atlas");
        for dir in ["src", "node_modules/pad", ".next/cache"] {
            fs::create_dir_all(project.join(dir)).unwrap();
        }
        fs::write(project.join("package.json"), r#"{"name":"atlas"}"#).unwrap();
        fs::write(project.join(".gitignore"), "node_modules\n.next\n").unwrap();
        fs::write(project.join("src/main.js"), "export {}\n").unwrap();
        fs::write(project.join("node_modules/pad/blob.bin"), vec![7; 400_000]).unwrap();
        fs::write(project.join(".next/cache/0.pack"), vec![7; 90_000]).unwrap();
        let git = |args: &[&str]| run(&home, &project, "git", args);
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "-m",
            "one",
        ]);

        let engine = env!("CARGO_BIN_EXE_qtclean");
        let work = home.join("Work");
        let report = run(
            &home,
            &home,
            engine,
            &[
                "scan",
                "--root",
                work.to_str().unwrap(),
                "--workspace-only",
                "--no-docker",
            ],
        );
        let folder = home.join("app");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("last.json"), &report).unwrap();
        let report: Value = serde_json::from_slice(&report).unwrap();
        let id = report["projects"][0]["id"].as_str().unwrap().to_owned();
        let desk = folder.join("desk.json");
        let info = json!({"access": access, "project": id, "scan": report["scan_id"]});
        fs::write(&desk, info.to_string()).unwrap();
        // The guide the agent starts with, and one ready-made command beside it.
        let guide = home.join("agent/project.md");
        fs::create_dir_all(home.join("agent/playbooks")).unwrap();
        fs::write(&guide, "The guide.").unwrap();
        fs::write(
            home.join("agent/playbooks/squeeze.md"),
            "# Squeeze the project\n",
        )
        .unwrap();
        let mut server = Command::new(engine)
            .args(["mcp", "--report-dir"])
            .arg(&folder)
            .args(["--project", &id, "--desk"])
            .arg(&desk)
            .arg("--guide")
            .arg(&guide)
            .env("HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            requests: server.stdin.take().unwrap(),
            replies: BufReader::new(server.stdout.take().unwrap()),
            server,
            _temp: temp,
            home,
            project,
            sent: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.sent += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.sent, "method": method, "params": params});
        writeln!(self.requests, "{line}").unwrap();
        let mut reply = String::new();
        self.replies.read_line(&mut reply).unwrap();
        serde_json::from_str::<Value>(&reply).unwrap()["result"].take()
    }

    /// Calls one tool. `Err` carries the text of a refused call.
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let reply = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let text = reply["content"][0]["text"].as_str().unwrap().to_owned();
        if reply["isError"] == true {
            return Err(text);
        }
        // The survey and a playbook answer with plain text; every other tool with JSON.
        Ok(match serde_json::from_str::<Value>(&text) {
            Ok(mut answer) => answer["result"].take(),
            Err(_) => Value::String(text),
        })
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn names(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item[key].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_agent_reads_the_project_without_shell_commands() {
    let mut desk = Desk::open("ask");
    let tools = desk.request("tools/list", json!({}));
    let offered = names(&tools["tools"], "name");
    for tool in ["contents", "find", "git", "inventory", "inspect", "trash"] {
        assert!(offered.contains(&tool.to_owned()), "{offered:?}");
    }
    let trash = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "trash")
        .unwrap();
    assert_eq!(trash["inputSchema"]["required"], json!(["paths", "reason"]));

    // The folder as `du` would show it, with the engine's word on every child.
    let listed = desk.call("contents", json!({})).unwrap();
    let entries = listed["entries"].as_array().unwrap();
    let entry = |name: &str| entries.iter().find(|e| e["name"] == name).unwrap();
    assert_eq!(entries[0]["name"], "node_modules", "{listed}");
    assert!(entry("node_modules")["bytes"].as_u64().unwrap() >= 400_000);
    assert_eq!(entry("node_modules")["movable"], true);
    assert_eq!(entry("src")["movable"], false, "tracked source stays");
    assert!(entry("src")["reason"].is_string());

    let found = desk.call("find", json!({"name": "BLOB"})).unwrap();
    assert_eq!(
        names(&found["matches"], "path"),
        ["node_modules/pad/blob.bin"]
    );
    let folders = desk
        .call("find", json!({"name": ".next", "kind": "dir"}))
        .unwrap();
    assert_eq!(names(&folders["matches"], "path"), [".next"]);
    assert!(desk.call("find", json!({"relative": "../.."})).is_err());

    let git = desk.call("git", json!({})).unwrap();
    assert_eq!(
        (
            &git["branch"],
            &git["changed"],
            &git["untracked"],
            &git["local_only_commits"]
        ),
        (&json!("main"), &json!(0), &json!(0), &json!(1))
    );

    // Who keeps an object busy: this test holds a source file open.
    let open = fs::File::open(desk.project.join("src/main.js")).unwrap();
    let busy = desk.call("holders", json!({"relative": "src"})).unwrap();
    let pids: Vec<_> = busy["processes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["pid"].as_u64().unwrap())
        .collect();
    assert!(pids.contains(&u64::from(std::process::id())), "{busy}");
    drop(open);
    assert!(desk.call("holders", json!({"relative": "../.."})).is_err());

    // A link is named by the first characters of its id, as the brief prints it.
    let page = desk.call("inventory", json!({})).unwrap();
    let short = page["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(short.len(), 8);
    let one = desk.call("inspect", json!({"id": short})).unwrap();
    assert!(
        one["path"]
            .as_str()
            .unwrap()
            .starts_with(desk.project.to_str().unwrap())
    );
    // The owners are found for the short id as well: an empty list would read as "nobody
    // else uses this".
    assert_eq!(one["owners"], json!([desk.project]));
    assert!(desk.call("inspect", json!({"id": "zzzzzzzz"})).is_err());
    // Several links in one call. An unknown id is answered in its place.
    let both = desk
        .call("inspect", json!({"ids": [short, "zzzzzzzz"]}))
        .unwrap();
    assert_eq!(both["items"][0]["id"], json!(short));
    assert_eq!(both["items"][0]["owners"], json!([desk.project]));
    assert!(both["items"][1]["error"].is_string());
}

#[test]
fn nothing_moves_without_the_engine_and_the_owner() {
    let mut desk = Desk::open("read");
    let inside = |name: &str| desk.project.join(name).to_string_lossy().into_owned();
    let (deps, source, outside) = (
        inside("node_modules"),
        inside("src/main.js"),
        desk.home.join("Work").to_string_lossy().into_owned(),
    );
    let moved = desk
        .call(
            "trash",
            json!({"paths": [deps, source, outside], "reason": "освободить место"}),
        )
        .unwrap();
    let results = moved["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|r| r["moved"] == false), "{moved}");
    // What the engine refuses is never put to the owner; the rest waits for an answer that
    // read-only access does not give.
    let reason = |path: &str| {
        results.iter().find(|r| r["path"] == path).unwrap()["reason"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(reason(&deps), "Владелец не подтвердил перенос.");
    assert_ne!(reason(&source), "Владелец не подтвердил перенос.");
    assert_ne!(reason(&outside), "Владелец не подтвердил перенос.");
    assert!(desk.project.join("node_modules/pad/blob.bin").exists());
    assert!(!desk.home.join("app/desk.ask").exists());
    assert!(
        desk.call("trash", json!({"paths": [], "reason": "x"}))
            .is_err()
    );
}

/// The owner's answer, played the way the app gives it.
#[cfg(target_os = "macos")]
fn owner_allows(folder: PathBuf) -> std::thread::JoinHandle<Value> {
    std::thread::spawn(move || {
        loop {
            if let Ok(raw) = fs::read(folder.join("desk.ask"))
                && let Ok(request) = serde_json::from_slice::<Value>(&raw)
            {
                let reply = json!({"id": request["id"], "allow": true});
                fs::write(folder.join("desk.answer.tmp"), reply.to_string()).unwrap();
                fs::rename(folder.join("desk.answer.tmp"), folder.join("desk.answer")).unwrap();
                return request;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    })
}

/// One call, one confirmation: the owner is shown exactly what the engine lets go, the rest
/// comes back refused, and every move leaves a receipt. The objects go to the real Finder
/// Trash, which is where the engine puts things, and are deleted from it by their receipts.
#[cfg(target_os = "macos")]
#[test]
fn one_confirmation_moves_the_list_the_owner_saw() {
    let mut desk = Desk::open("ask");
    let inside = |name: &str| desk.project.join(name).to_string_lossy().into_owned();
    let (deps, build, source) = (
        inside("node_modules"),
        inside(".next"),
        inside("src/main.js"),
    );
    let owner = owner_allows(desk.home.join("app"));
    let moved = desk
        .call(
            "trash",
            json!({"paths": [deps, build, source, deps], "reason": "пересобирается", "unlock": true}),
        )
        .unwrap();
    let shown = owner.join().unwrap();
    // Nothing here is under a lock, so the owner's word on protected data unlocks nothing.
    assert_eq!(
        shown["detail"],
        format!("Объектов: 2, под замком: 0\n{deps}\n{build}")
    );
    assert_eq!(
        shown["items"],
        json!([{"path": deps, "locked": false, "cautions": []},
            {"path": build, "locked": false, "cautions": []}])
    );
    assert_eq!(
        (&shown["unlock"], &shown["note"]),
        (&json!(false), &json!("пересобирается"))
    );

    let results = moved["results"].as_array().unwrap();
    assert_eq!(
        results.len(),
        3,
        "a path named twice is one object: {moved}"
    );
    let receipts: Vec<PathBuf> = results
        .iter()
        .filter(|r| r["moved"] == true)
        .map(|r| PathBuf::from(r["receipt"]["trash"].as_str().unwrap()))
        .collect();
    assert_eq!(receipts.len(), 2, "{moved}");
    assert!(!desk.project.join("node_modules").exists() && !desk.project.join(".next").exists());
    assert!(desk.project.join("src/main.js").exists());
    let journal = fs::read_to_string(desk.home.join("app/desk.moved")).unwrap();
    assert_eq!(journal.lines().count(), 2);
    for receipt in receipts {
        assert!(receipt.exists(), "{}", receipt.display());
        fs::remove_dir_all(receipt).unwrap();
    }
}

/// The owner's answer to the next request, played the way the app gives it. An answer the
/// owner gives in person names the kind of the request.
fn owner_answers(folder: PathBuf, allow: bool) -> std::thread::JoinHandle<Value> {
    app_answers(folder, allow, true, || {})
}
/// The app's answer to the next request: in person it names the kind, on a standing
/// permission it names none. `meanwhile` runs before the answer is written.
fn app_answers(
    folder: PathBuf,
    allow: bool,
    in_person: bool,
    meanwhile: impl FnOnce() + Send + 'static,
) -> std::thread::JoinHandle<Value> {
    std::thread::spawn(move || {
        loop {
            if let Ok(raw) = fs::read(folder.join("desk.ask"))
                && let Ok(request) = serde_json::from_slice::<Value>(&raw)
            {
                meanwhile();
                let mut reply = json!({"id": request["id"], "allow": allow});
                if in_person {
                    reply["kind"] = request["kind"].clone();
                }
                fs::write(folder.join("desk.answer.tmp"), reply.to_string()).unwrap();
                fs::rename(folder.join("desk.answer.tmp"), folder.join("desk.answer")).unwrap();
                return request;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    })
}

/// The short id of the row of this kind, as the brief prints it.
fn short_of(brief: &str, kind: &str) -> String {
    let line = brief
        .lines()
        .find(|line| line.split_whitespace().nth(4) == Some(kind))
        .unwrap_or_else(|| panic!("{kind}: {brief}"));
    line.split_whitespace().next().unwrap().to_owned()
}

/// The board through the agent's eyes: the survey as text, the engine's plan for a few of its
/// rows, one confirmation that carries it out, a proposal for the board, and the written
/// steps of a ready-made command. Nothing here goes to the Trash: the plan packs the store.
#[test]
fn the_agent_surveys_plans_and_proposes_through_the_board_s_tools() {
    let mut desk = Desk::open("ask");
    let tools = desk.request("tools/list", json!({}));
    let offered = names(&tools["tools"], "name");
    for tool in ["survey", "trim", "propose", "playbook"] {
        assert!(offered.contains(&tool.to_owned()), "{offered:?}");
    }

    let brief = desk.call("survey", json!({})).unwrap();
    let brief = brief.as_str().unwrap().to_owned();
    assert!(brief.starts_with("Project atlas\nFolder: "), "{brief}");
    assert!(brief.contains("\nhistory — the Git store, "), "{brief}");
    let (pack, modules) = (
        short_of(&brief, "git-compact"),
        short_of(&brief, "node-modules"),
    );
    assert_eq!(pack.len(), 8);
    // The text reaches the agent line by line, not as one quoted string.
    // The free space of the disk is not the project's: it moves while anything else writes.
    let steady = |text: &str| {
        let lines = text.lines().filter(|line| !line.starts_with("Disk: "));
        lines.collect::<Vec<_>>().join("\n")
    };
    let raw = desk.request("tools/call", json!({"name": "survey", "arguments": {}}));
    let raw = raw["content"][0]["text"].as_str().unwrap();
    assert!(raw.starts_with("Project atlas\nFolder: "), "{raw}");
    assert_eq!(steady(raw), steady(&brief));

    // Without apply: the plan as the owner will see it, without the owner's token.
    let plan = desk.call("trim", json!({"cut": [pack]})).unwrap();
    assert!(plan.get("token").is_none(), "{plan}");
    assert_eq!(plan["ready"], true);
    assert_eq!(plan["steps"][0]["kind"], "history", "{plan}");
    assert!(desk.call("trim", json!({"cut": ["zzzzzzzz"]})).is_err());
    assert!(desk.call("trim", json!({})).is_err());

    // The owner says no: nothing changes.
    let app = desk.home.join("app");
    let store = desk.project.join(".git/objects/pack");
    let packs = || fs::read_dir(&store).unwrap().count();
    let before = packs();
    let owner = owner_answers(app.clone(), false);
    let refused = desk
        .call(
            "trim",
            json!({"cut": [pack], "apply": true, "reason": "сжать"}),
        )
        .unwrap();
    let asked = owner.join().unwrap();
    assert_eq!(refused["done"], false);
    assert_eq!(packs(), before);
    assert_eq!(
        (&asked["kind"], &asked["tool"]),
        (&json!("trim"), &json!("trim"))
    );
    assert_eq!(
        (&asked["unlock"], &asked["in_person"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(asked["items"][0]["kind"], "history");
    assert_eq!(asked["items"][0]["locked"], false);
    assert_eq!(asked["note"], "сжать");
    assert!(
        asked["detail"]
            .as_str()
            .unwrap()
            .starts_with("Разобрать проект atlas")
    );
    assert!(asked.get("token").is_none() && !asked.to_string().contains("token"));

    // The owner says yes: the store is packed and the receipt has its size before and after.
    let owner = owner_answers(app.clone(), true);
    let receipt = desk
        .call("trim", json!({"cut": [pack], "apply": true}))
        .unwrap();
    owner.join().unwrap();
    assert_eq!(receipt["done"], true, "{receipt}");
    let packed = &receipt["history"]["compact"];
    assert!(
        packed["before"].is_u64() && packed["after"].is_u64(),
        "{receipt}"
    );
    assert!(packs() > before, "the loose objects are packed now");

    // A proposal for the board: whole ids, a reason each, nothing moves.
    let proposed = desk
        .call(
            "propose",
            json!({"cut": [{"id": modules, "reason": "пересобирается"}],
                "leave": [{"id": pack, "reason": "уже сжато"}], "note": "быстрый взгляд"}),
        )
        .unwrap();
    assert_eq!(
        (&proposed["cut"], &proposed["leave"]),
        (&json!(1), &json!(1))
    );
    let written: Value =
        serde_json::from_slice(&fs::read(app.join("desk.proposal")).unwrap()).unwrap();
    let whole = written["cut"][0]["id"].as_str().unwrap();
    assert!(
        whole.len() == 64 && whole.starts_with(&modules),
        "{written}"
    );
    assert_eq!(written["cut"][0]["state"], "free");
    assert_eq!(written["leave"][0]["reason"], "уже сжато");
    assert_eq!(written["note"], "быстрый взгляд");
    assert!(desk.project.join("node_modules/pad/blob.bin").exists());
    let unknown = json!({"cut": [{"id": "zzzzzzzz", "reason": "x"}]});
    assert!(desk.call("propose", unknown).is_err());
    let twice =
        json!({"cut": [{"id": modules, "reason": "x"}], "leave": [{"id": modules, "reason": "y"}]});
    assert!(desk.call("propose", twice).is_err());

    // The written steps of a ready-made command lie beside the guide.
    let squeeze = desk.call("playbook", json!({"name": "squeeze"})).unwrap();
    assert_eq!(squeeze, "# Squeeze the project\n");
    assert!(desk.call("playbook", json!({"name": "rm -rf"})).is_err());
    let missing = desk.call("playbook", json!({"name": "deep"})).unwrap_err();
    assert!(missing.contains("agent/playbooks/deep.md"), "{missing}");
}

#[test]
fn read_only_access_plans_but_never_carries_out() {
    let mut desk = Desk::open("read");
    let brief = desk.call("survey", json!({})).unwrap();
    let pack = short_of(brief.as_str().unwrap(), "git-compact");
    assert_eq!(
        desk.call("trim", json!({"cut": [pack]})).unwrap()["ready"],
        true
    );
    let refused = desk
        .call("trim", json!({"cut": [pack], "apply": true}))
        .unwrap_err();
    assert!(refused.contains("только чтение"), "{refused}");
    assert!(!desk.home.join("app/desk.ask").exists());
}

const UNSEEN: &str = "План снимает замок, делает снимок, режет историю или содержит больше 30 шагов: \
                      его подтверждает только владелец лично, а приложение ответило за него. \
                      Попросите владельца обновить QtClean или убрать эти строки на доске. Ничего \
                      не изменено.";

impl Desk {
    fn file(&self, name: &str, content: &str) {
        let path = self.project.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fn git(&self, args: &[&str]) -> String {
        let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let out = run(
            &self.home,
            &self.project,
            "git",
            &[&author[..], args].concat(),
        );
        String::from_utf8(out).unwrap()
    }
    fn brief(&mut self) -> String {
        let brief = self.call("survey", json!({})).unwrap();
        brief.as_str().unwrap().to_owned()
    }
}

/// A plan that unlocks rows, takes a snapshot or cuts the history waits for the owner in
/// person, with the steps that lift a lock first. The app's standing answer, which names no
/// kind, is told to the agent as what it is, and nothing moves.
#[test]
fn a_plan_only_the_owner_may_confirm_is_never_carried_out_on_the_app_s_word() {
    let mut desk = Desk::open("full");
    let app = desk.home.join("app");
    // Logs the project ignores, with a key inside: the row is locked.
    desk.file(".gitignore", "node_modules\n.next\nlogs/\n");
    desk.git(&["commit", "-q", "-am", "ignore logs"]);
    desk.file("logs/run.log", "started");
    desk.file("logs/.env", "KEY=1");
    let brief = desk.brief();
    let (logs, modules) = (short_of(&brief, "entry"), short_of(&brief, "node-modules"));
    assert!(
        brief.contains(&format!("{logs}  ")) && brief.contains("  locked  entry  logs"),
        "{brief}"
    );
    let standing = app_answers(app.clone(), true, false, || {});
    let said = desk
        .call(
            "trim",
            json!({"cut": [modules, logs], "unlock": [logs], "apply": true}),
        )
        .unwrap();
    let asked = standing.join().unwrap();
    assert_eq!(said, json!({"done": false, "reason": UNSEEN}));
    assert_eq!(
        (&asked["in_person"], &asked["unlock"]),
        (&json!(true), &json!(true))
    );
    let items = asked["items"].as_array().unwrap();
    assert_eq!(items[0]["locked"], true, "{asked}");
    assert!(items[0]["path"].as_str().unwrap().ends_with("/logs"));
    assert_eq!(items[1]["locked"], false);
    assert!(desk.project.join("logs/.env").exists());
    assert!(desk.project.join("node_modules/pad/blob.bin").exists());

    // A snapshot, with an archive set up in the test's own folder.
    let engine = env!("CARGO_BIN_EXE_qtclean");
    let repo = desk.home.join("archive");
    let setup = Command::new(engine)
        .args(["vault", "setup", "--config"])
        .arg(&app)
        .args(["--repo", repo.to_str().unwrap(), "--password", "none"])
        .env("HOME", &desk.home)
        .output()
        .unwrap();
    if setup.status.success() {
        let pack = short_of(&brief, "git-compact");
        let standing = app_answers(app.clone(), true, false, || {});
        let said = desk
            .call(
                "trim",
                json!({"cut": [pack], "snapshot": true, "apply": true}),
            )
            .unwrap();
        let asked = standing.join().unwrap();
        assert_eq!(said, json!({"done": false, "reason": UNSEEN}));
        assert_eq!(
            (&asked["in_person"], &asked["unlock"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(asked["items"][0]["kind"], "snapshot", "{asked}");
    } else {
        eprintln!("restic не установлен: снимок не проверен");
    }

    // The history, with everything on a server of the project's own.
    let server = desk.home.join("server.git");
    run(
        &desk.home,
        &desk.home,
        "git",
        &["init", "-q", "--bare", server.to_str().unwrap()],
    );
    desk.git(&["remote", "add", "origin", server.to_str().unwrap()]);
    desk.git(&["push", "-q", "-u", "origin", "main"]);
    let brief = desk.brief();
    let cut = short_of(&brief, "git-shallow");
    let standing = app_answers(app.clone(), true, false, || {});
    let args = json!({"cut": [cut], "unlock": [cut], "apply": true});
    assert_eq!(desk.call("trim", args.clone()).unwrap()["reason"], UNSEEN);
    let asked = standing.join().unwrap();
    assert_eq!(asked["in_person"], true);
    assert_eq!(asked["items"][0]["locked"], true);
    assert_eq!(desk.git(&["rev-list", "--count", "HEAD"]).trim(), "2");
    // The owner's own refusal keeps its own sentence.
    let refused = owner_answers(app.clone(), false);
    let said = desk.call("trim", args.clone()).unwrap();
    refused.join().unwrap();
    assert_eq!(
        said["reason"],
        "Владелец не подтвердил план. Ничего не изменено."
    );
    // In person, the history is cut.
    let owner = owner_answers(app.clone(), true);
    let receipt = desk.call("trim", args).unwrap();
    owner.join().unwrap();
    assert_eq!(receipt["done"], true, "{receipt}");
    assert_eq!(receipt["history"]["shallow"]["checked"], true);
    assert_eq!(desk.git(&["rev-list", "--count", "HEAD"]).trim(), "1");
}

/// The owner confirmed a plan, and before it runs a key lands inside a folder the plan takes:
/// the plan carried out would be another one, so nothing moves.
#[test]
fn a_lock_that_appears_before_the_run_stops_the_plan_the_owner_saw() {
    let mut desk = Desk::open("ask");
    let app = desk.home.join("app");
    desk.file(".gitignore", "node_modules\n.next\nlogs/\n");
    desk.git(&["commit", "-q", "-am", "ignore logs"]);
    desk.file("logs/deep/run.log", "started");
    let brief = desk.brief();
    let logs = short_of(&brief, "entry");
    let key = desk.project.join("logs/deep/.env");
    let late = key.clone();
    let owner = app_answers(app, true, true, move || fs::write(late, "KEY=1").unwrap());
    let args = json!({"cut": [logs], "unlock": [logs], "apply": true});
    let refused = desk.call("trim", args).unwrap_err();
    let asked = owner.join().unwrap();
    assert_eq!(asked["in_person"], true);
    assert_eq!(
        asked["items"][0]["locked"], false,
        "free when the owner saw it"
    );
    assert!(
        refused.contains("изменился после показа плана"),
        "{refused}"
    );
    assert!(desk.project.join("logs/deep/run.log").exists() && key.exists());
}

/// A ready choice, the children of an unfolded folder, and ids of the wrong kind.
#[test]
fn presets_unfolded_folders_and_ids_of_the_other_kind_through_the_tools() {
    let mut desk = Desk::open("ask");
    desk.file(".gitignore", "node_modules\n.next\nlogs/\n");
    desk.git(&["commit", "-q", "-am", "ignore logs"]);
    desk.file("logs/a/run.log", "started");
    desk.file("logs/b/run.log", "started again");
    let brief = desk.brief();
    let (pack, modules) = (
        short_of(&brief, "git-compact"),
        short_of(&brief, "node-modules"),
    );
    let squeeze = desk.call("trim", json!({"preset": "squeeze"})).unwrap();
    let kinds: Vec<&str> = squeeze["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["kind"].as_str().unwrap())
        .collect();
    assert!(
        kinds.contains(&"part") && kinds.ends_with(&["history"]),
        "{squeeze}"
    );
    assert!(squeeze.get("token").is_none());

    // The children of `logs`, as rows with ids of their own.
    let logs = short_of(&brief, "entry");
    let inside = desk.call("survey", json!({"inside": [logs]})).unwrap();
    let inside = inside.as_str().unwrap().to_owned();
    assert!(inside.starts_with("Inside: 2 rows."), "{inside}");
    let child = short_of(&inside, "entry");
    // A child is proposed by its id once its folder is named in `inside`.
    let proposal = json!({"cut": [{"id": child, "reason": "журнал прогона"}]});
    assert!(desk.call("propose", proposal.clone()).is_err());
    let mut unfolded = proposal;
    unfolded["inside"] = json!([logs]);
    assert_eq!(desk.call("propose", unfolded).unwrap()["cut"], 1);
    let written = fs::read(desk.home.join("app/desk.proposal")).unwrap();
    let written: Value = serde_json::from_slice(&written).unwrap();
    assert!(
        written["cut"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with(&child)
    );
    // And cut by it the same way.
    let plan = desk
        .call("trim", json!({"inside": [logs], "cut": [child]}))
        .unwrap();
    assert_eq!(plan["steps"].as_array().unwrap().len(), 1, "{plan}");

    // Ids of the other kind, and ids that are not ids.
    let page = desk.call("inventory", json!({})).unwrap();
    let finding = page["items"][0]["id"].as_str().unwrap().to_owned();
    let told = desk.call("trim", json!({"cut": [finding]})).unwrap_err();
    assert!(told.contains("id находки из сводки диалога"), "{told}");
    let told = desk.call("inspect", json!({"id": pack})).unwrap_err();
    assert_eq!(
        told,
        "Это id строки доски, а inspect принимает id находки из сводки диалога."
    );
    // A capital is put in by hand: an id of digits alone reads the same in upper case.
    let told = desk
        .call("trim", json!({"cut": [format!("A{}", &modules[1..])]}))
        .unwrap_err();
    assert!(told.contains("строчными буквами"), "{told}");
    let told = desk
        .call("trim", json!({"cut": [&modules[..5]]}))
        .unwrap_err();
    assert!(told.contains("не короче 8 знаков"), "{told}");
}
