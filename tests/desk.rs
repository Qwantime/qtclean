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
        let mut server = Command::new(engine)
            .args(["mcp", "--report-dir"])
            .arg(&folder)
            .args(["--project", &id, "--desk"])
            .arg(&desk)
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
        Ok(serde_json::from_str::<Value>(&text).unwrap()["result"].take())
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
