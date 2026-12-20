//! Two disposable projects named `harbor` under a private home folder, with made-up session
//! logs and a leftover, a real inventory of them, and a stand-in for QtArchitect.
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, SystemTime},
};

const ENGINE: &str = env!("CARGO_BIN_EXE_qtclean");
const DAY: u64 = 86_400;
/// What the stand-in does before its outcome: answers `--version`, notes its arguments, its
/// environment, the context and the modes of the context's folder and file, and says it began.
const NOTES: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "qt-architect 0.3.0"; exit 0; fi
seen=SEEN
printf '%s\n' "$@" > "$seen/args"
env > "$seen/env"
out=""; context=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift ;;
    --context) context="$2"; shift ;;
  esac
  shift
done
cp "$context" "$seen/context.json"
stat -f '%Lp' "$(dirname "$context")" "$context" > "$seen/modes"
echo '{"t":0.1,"event":"start","text":"harbor"}' >&2
"#;
/// A record written with the title `TITLE`, as QtArchitect prints its result.
pub const WRITTEN: &str = r#"echo '{"t":0.5,"event":"agent","text":"sonnet"}' >&2
printf '# %s\n' "TITLE" > "$out"
echo '{"t":1.0,"event":"written","text":"ok"}' >&2
printf '{"out":"%s","title":"TITLE","cards":4,"dropped":1,"kept":30,"assumed":2,"state":"active","snapshot":"s1","model":"claude-sonnet-5-5","cached":false,"redacted":0,"partial":true,"usage":{"input":10,"output":5039,"cache_read":96984,"cache_write":36102,"cost_usd":0.2045,"seconds":35.2}}\n' "$out"
"#;
/// A run that waits until it is told to stop, then answers as QtArchitect does.
pub const HANG: &str = r#"trap 'echo term > "$seen/term"; echo "{\"error\":{\"kind\":\"cancelled\",\"message\":\"Отменено.\"},\"usage\":null}"; exit 1' TERM
echo '{"t":30.0,"event":"waiting","text":"30"}' >&2
sleep 600 & wait $!
"#;

/// A failure of this kind with this exit code, as QtArchitect prints it.
pub fn failing(kind: &str, code: i32) -> String {
    let answer = json!({"error": {"kind": kind, "message": format!("Сообщение {kind}")},
        "usage": {"cost_usd": 0.01}});
    format!("echo '{answer}'\nexit {code}\n")
}

/// `~/Work/harbor` and `~/Work/sea/harbor` in a private home folder; the first has session logs
/// in two folders that hold logs of other working folders too, one log of a helper agent, and
/// a leftover. Beside the home: the app's folder with the
/// inventory, a temporary folder of the engine's own, and the stand-in with what it noted.
pub struct Bench {
    _dir: tempfile::TempDir,
    base: PathBuf,
    pub home: PathBuf,
    pub root: PathBuf,
    pub other: PathBuf,
    pub scan: String,
}
impl Bench {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let home = base.join("home");
        let (root, other) = (home.join("Work/harbor"), home.join("Work/sea/harbor"));
        for folder in ["app", "tmp", "seen", "bin"] {
            fs::create_dir_all(base.join(folder)).unwrap();
        }
        let mut bench = Self {
            _dir: dir,
            base,
            home,
            root,
            other,
            scan: String::new(),
        };
        let files = [
            ("package.json", "{\"name\": \"harbor\"}"),
            ("src/main.rs", "fn main() {}"),
            (".gitignore", "node_modules/\n"),
            ("node_modules/pkg/index.js", "module.exports = 1"),
        ];
        for project in [&bench.root, &bench.other] {
            for (name, content) in files {
                fs::create_dir_all(project.join(name).parent().unwrap()).unwrap();
                fs::write(project.join(name), content).unwrap();
            }
            git(project, &["init", "-q", "-b", "main"]);
            git(project, &["add", "-A"]);
            git(project, &["commit", "-q", "-m", "one"]);
        }
        // Claude Code keeps the logs of `~/Work_harbor` with those of `~/Work/harbor`, and
        // those of `~/Work/harbor-я` with those of `~/Work/harbor/я`: each pair is spelled
        // alike. The newest log of each folder is the project's, so the inventory gives both
        // folders to `harbor`.
        let inner = bench.root.join("я");
        fs::create_dir_all(&inner).unwrap();
        let work = bench.home.join("Work");
        let logs = [
            (&bench.root, "one.jsonl", bench.root.clone(), 0),
            (&bench.root, "two.jsonl", bench.root.clone(), 0),
            (
                &bench.root,
                "one/subagents/agent.jsonl",
                bench.root.clone(),
                0,
            ),
            (
                &bench.root,
                "three.jsonl",
                bench.home.join("Work_harbor"),
                DAY,
            ),
            (&inner, "four.jsonl", inner.clone(), 0),
            (&inner, "five.jsonl", work.join("harbor-я"), DAY),
        ];
        for (folder, name, cwd, age) in logs {
            let log = bench.logs(folder).join(name);
            fs::create_dir_all(log.parent().unwrap()).unwrap();
            let line = json!({"type": "user", "cwd": cwd, "message": "x"});
            fs::write(&log, format!("{line}\n")).unwrap();
            let file = fs::File::options().write(true).open(&log).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        let leftover = bench.home.join("Library/Caches/harbor");
        fs::create_dir_all(&leftover).unwrap();
        fs::write(leftover.join("cache.bin"), vec![3; 9_000]).unwrap();
        let out = bench.engine(&["scan", "--root", work.to_str().unwrap(), "--no-docker"]);
        assert!(out.status.success(), "{out:?}");
        fs::write(bench.path("app/last.json"), &out.stdout).unwrap();
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        bench.scan = report["scan_id"].as_str().unwrap().to_owned();
        bench
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }
    pub fn app(&self) -> String {
        self.path("app").to_str().unwrap().to_owned()
    }
    /// Claude Code's folder of the session logs of a working folder.
    pub fn logs(&self, cwd: &Path) -> PathBuf {
        let spelled = cwd.to_str().unwrap().chars();
        let spelled = spelled.map(|c| if c.is_ascii_alphanumeric() { c } else { '-' });
        self.home
            .join(".claude/projects")
            .join(spelled.collect::<String>())
    }
    /// Where the records go by default.
    pub fn records(&self) -> PathBuf {
        self.home.join("Documents/QtClean/Записки")
    }
    /// The stand-in, with this outcome.
    pub fn fake(&self, outcome: &str) -> PathBuf {
        let program = self.path("bin/qt-architect");
        let seen = self.path("seen");
        let script = NOTES.replace("SEEN", seen.to_str().unwrap()) + outcome;
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }
    /// The engine with the private home and temporary folders, the stand-in as QtArchitect,
    /// and a variable of the test's own that must not reach QtArchitect.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(ENGINE);
        command
            .args(args)
            .env("HOME", &self.home)
            .env("TMPDIR", self.path("tmp"))
            .env("USER", "tester")
            .env("LOGNAME", "tester")
            .env("LANG", "ru_RU.UTF-8")
            .env("QTCLEAN_ARCHITECT", self.path("bin/qt-architect"))
            .env("QTCLEAN_TEST_SECRET", "1");
        command
    }
    pub fn engine(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
    pub fn id(&self, root: &Path) -> String {
        qtclean::model::digest(root.as_os_str().as_encoded_bytes())
    }
    /// A command with the inventory's flags for the project at `root`.
    pub fn about(&self, command: &str, root: &Path, extra: &[&str]) -> Command {
        let report = self.path("app/last.json");
        let (report, id, app) = (report.to_str().unwrap(), self.id(root), self.app());
        let mut args = vec![command, "--report", report, "--scan", &self.scan];
        args.extend(["--project", &id, "--config", &app]);
        args.extend(extra);
        self.command(&args)
    }
    /// `record` for the project at `root` with these options.
    pub fn record(&self, root: &Path, extra: &[&str]) -> Output {
        self.about("record", root, extra).output().unwrap()
    }
    /// What the stand-in noted under this name.
    pub fn seen(&self, name: &str) -> String {
        fs::read_to_string(self.path("seen").join(name)).unwrap()
    }
    /// The context the stand-in was given last.
    pub fn context(&self) -> Value {
        serde_json::from_str(&self.seen("context.json")).unwrap()
    }
    /// Nothing of a context is left in the temporary folder.
    pub fn tidy(&self) {
        let left: Vec<_> = fs::read_dir(self.path("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
    }
    /// Nothing was written and nothing noted, and nothing of a run is left beside the records.
    pub fn untouched(&self) {
        let index = fs::read(self.path("app/records.json")).unwrap_or_else(|_| b"{}".into());
        let index: Value = serde_json::from_slice(&index).unwrap();
        assert!(
            index["notes"].as_array().is_none_or(Vec::is_empty),
            "{index}"
        );
        let left = fs::read_dir(self.records()).into_iter().flatten().count();
        assert_eq!(left, 0);
        self.tidy();
    }
    /// What lies in the records folder, by name.
    pub fn listed(&self) -> Vec<String> {
        let entries = fs::read_dir(self.records()).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn git(dir: &Path, args: &[&str]) {
    let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
    let out = Command::new("git")
        .args(author)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}
/// The document a command printed.
pub fn answer(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{out:?}"))
}
