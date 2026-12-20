//! The survey and the plan of a project made for each test: a temporary folder plays the home
//! folder, the project is a real Git repository, the inventory is written by hand, and open
//! files are fixed by the test.
mod brief;
mod checkouts;
mod history;
mod kept;
mod nested;
mod plan;
mod survey;

use super::{
    Choice, Request,
    apply::Hands,
    look::{Look, Scope, local::BUDGET},
    plan::Plan,
};
use crate::{
    cleanup::Outcome,
    docker::Containers,
    host::{Activity, git},
    model::digest,
    owner::Watch,
    scope::Snapshot,
};
use serde_json::{Value, json};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub(super) struct Fixture {
    _dir: tempfile::TempDir,
    pub home: PathBuf,
    pub root: PathBuf,
    report: PathBuf,
    app: PathBuf,
    id: String,
    findings: Vec<Value>,
    links: Vec<Value>,
    /// Other projects of the inventory.
    others: Vec<Value>,
    /// Folders no walk can enter, opened again when the fixture goes.
    closed: Vec<PathBuf>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for closed in &self.closed {
            let _ = fs::set_permissions(closed, fs::Permissions::from_mode(0o755));
        }
    }
}
/// Folders the fixture's Git ignores, for the tests that make them.
const IGNORED: &str = "node_modules/\noutput/\nlogs/\n.env\nbackups/\n*.tmp\n.worktrees/\nvendor/\n\
    tools/\ndeep/\nbig/\n";
impl Fixture {
    /// `harbor`: tracked source, a tracked coverage report, ignored dependencies, logs, output
    /// with a setting inside, and backups, a setting, new work, and the log of an agent's
    /// session outside the folder. Without `git` the same files lie in a folder that no
    /// repository encloses.
    pub fn new(git: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let root = home.join("Work/harbor");
        let mut fixture = Self {
            _dir: dir,
            id: digest(root.as_os_str().as_encoded_bytes()),
            report: home.join("app/last.json"),
            app: home.join("app"),
            home,
            root,
            findings: vec![],
            links: vec![],
            others: vec![],
            closed: vec![],
        };
        fs::create_dir_all(&fixture.app).unwrap();
        for (name, content) in [
            ("src/main.rs", "fn main() {}"),
            ("package.json", "{}"),
            ("tauri.conf.json", r#"{"identifier": "dev.acme.harbor"}"#),
            ("coverage/index.html", "<p>report</p>"),
            (".gitignore", IGNORED),
            ("node_modules/pkg/index.js", "module.exports = 1"),
            ("logs/app.log", "started"),
            ("output/run.log", "started"),
            ("output/a/b.txt", "result"),
            ("output/.env.local", "TOKEN=1"),
            (".env", "SECRET=1"),
            ("backups/db.sql", "dump"),
        ] {
            fixture.file(name, content);
        }
        if git {
            fixture.git(&["init", "-q", "-b", "main"]);
            let tracked = [
                "src",
                "package.json",
                "tauri.conf.json",
                "coverage",
                ".gitignore",
            ];
            fixture.git(&[&["add"][..], &tracked].concat());
            fixture.git(&["commit", "-q", "-m", "one"]);
        }
        fixture.file("notes.md", "new work");
        let root = fixture.root.clone();
        let link = |path: &str| root.join(path);
        let log = fixture.home.join(".claude/projects/-Work-harbor");
        fs::create_dir_all(&log).unwrap();
        let head = json!({"type": "user", "cwd": fixture.root});
        fs::write(log.join("one.jsonl"), format!("{head}\n")).unwrap();
        fixture.finding("node-modules", "packages", "review", &link("node_modules"));
        fixture.finding("coverage", "build", "review", &link("coverage"));
        fixture.finding("backups", "workspace", "protected", &link("backups"));
        fixture.finding("claude-sessions", "agents", "protected", &log);
        fixture.links.last_mut().unwrap()["relation"] = json!("session_log");
        // The folder of every Claude project, linked to none: it protects the logs.
        let projects = fixture.home.join(".claude/projects");
        fixture
            .findings
            .push(json!({"id": "history", "rule": "claude-history",
            "group": "agents", "verdict": "protected", "path": projects, "action": null}));
        fixture.save();
        fixture
    }
    pub fn file(&self, name: &str, content: &str) {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    pub fn git(&self, args: &[&str]) {
        self.git_in(&self.root, args);
    }
    pub fn git_in(&self, dir: &Path, args: &[&str]) {
        let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let reply = git(dir, &[&author[..], args].concat()).unwrap();
        assert!(reply.success(), "git {args:?}");
    }
    /// A finding linked to the project as a folder of it.
    pub fn finding(&mut self, rule: &str, group: &str, verdict: &str, path: &Path) -> String {
        let id = format!("{rule}-{}", self.findings.len());
        let title = format!("{rule} · находка");
        self.findings.push(
            json!({"id": id, "rule": rule, "title": title, "group": group,
            "verdict": verdict, "path": path, "bytes": 1000, "partial": false, "action": null}),
        );
        self.links
            .push(json!({"finding_id": id, "relation": "directory"}));
        id
    }
    /// Another project of the inventory inside this one's folder: a few thousand files, a large
    /// folder, and a folder that no walk can enter. Its root is the answer.
    pub fn nest(&mut self, name: &str) -> PathBuf {
        let root = self.root.join(name);
        self.file(&format!("{name}/package.json"), "{}");
        for n in 0..2000 {
            self.file(&format!("{name}/src/m{}/f{n}.js", n / 100), "x");
        }
        for n in 0..4 {
            let big = root.join(format!("big/part{n}.bin"));
            fs::create_dir_all(big.parent().unwrap()).unwrap();
            fs::write(big, vec![7; 1_000_000]).unwrap();
        }
        let closed = root.join("closed");
        fs::create_dir_all(&closed).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        self.closed.push(closed);
        let id = digest(root.as_os_str().as_encoded_bytes());
        self.others
            .push(json!({"id": id, "path": root, "links": []}));
        root
    }
    /// Another project is linked to this finding too.
    pub fn share(&mut self, finding: &str) {
        let other = self.home.join(format!("Work/other-{}", self.others.len()));
        fs::create_dir_all(&other).unwrap();
        let links = json!([{"finding_id": finding, "relation": "directory"}]);
        let id = digest(other.as_os_str().as_encoded_bytes());
        self.others
            .push(json!({"id": id, "path": other, "links": links}));
    }
    pub fn save(&self) {
        let project = json!({"id": self.id, "path": self.root, "links": self.links});
        let mut projects = vec![project];
        projects.extend(self.others.iter().cloned());
        let saved = json!({"schema": 1, "scan_id": "scan-1", "roots": [self.home.join("Work")],
            "projects": projects, "findings": self.findings});
        fs::write(&self.report, saved.to_string()).unwrap();
    }
    pub fn request(&self) -> Request<'_> {
        Request {
            report: &self.report,
            scan: "scan-1",
            project: &self.id,
            config: &self.app,
            home: &self.home,
        }
    }
    /// One look with these paths open in some process.
    fn looked<T>(&self, busy: &[&Path], scope: Scope, then: impl FnOnce(Look) -> T) -> T {
        let snapshot = Snapshot::load(&self.report, "scan-1").unwrap();
        let sight = || Ok(self.watch(&snapshot, busy));
        let request = self.request();
        then(Look::observe(&request, &snapshot, sight, scope).unwrap())
    }
    /// The watch of a test: these paths are open in some process, and there is no Docker.
    fn watch<'a>(&'a self, snapshot: &'a Snapshot, busy: &[&Path]) -> Watch<'a> {
        let activity = Activity::fixed(busy);
        Watch::fixed(snapshot, &self.home, activity, Containers::Absent)
    }
    pub fn survey(&self, busy: &[&Path], tails: bool) -> Value {
        self.survey_within(busy, tails, BUDGET)
    }
    /// A survey whose searches inside folders stop after `budget` entries.
    pub fn survey_within(&self, busy: &[&Path], tails: bool, budget: usize) -> Value {
        let scope = Scope {
            tails,
            measure: true,
            budget,
        };
        let survey = self.looked(busy, scope, |look| look.survey().unwrap());
        serde_json::to_value(&survey).unwrap()
    }
    pub fn unfold(&self, path: &[&str]) -> io::Result<Value> {
        let scope = Scope {
            tails: false,
            measure: false,
            budget: BUDGET,
        };
        self.looked(&[], scope, |mut look| {
            let mut last = (vec![], false);
            for id in path {
                last = look.unfold(id)?;
            }
            let unfolded = look.unfolded(last.0, last.1);
            Ok(serde_json::to_value(&unfolded).unwrap())
        })
    }
    pub fn plan(&self, busy: &[&Path], choice: &Choice) -> io::Result<Plan> {
        let snapshot = Snapshot::load(&self.report, "scan-1").unwrap();
        let request = self.request();
        let sight = || Ok(self.watch(&snapshot, busy));
        Plan::look(&request, &snapshot, sight, choice)
    }
    /// Carries a plan out with `trash` in place of the Finder's Trash, as its receipt.
    pub fn carry(
        &self,
        plan: &Plan,
        choice: &Choice,
        trash: &dyn Fn(&Path) -> io::Result<Outcome>,
    ) -> Value {
        let cut = |way, progress: &mut (dyn io::Write + Send)| {
            crate::history::shallow(&self.root, &self.app, &plan.others, way, progress)
        };
        let stop = || false;
        let hands = Hands {
            trash,
            cut: &cut,
            stop: &stop,
        };
        self.carry_with(plan, choice, &hands)
    }
    /// Carries a plan out with the test's own hands.
    pub fn carry_with(&self, plan: &Plan, choice: &Choice, hands: &Hands) -> Value {
        let receipt = plan.carry_out_with(&self.request(), choice, &mut io::sink(), hands);
        serde_json::to_value(&receipt).unwrap()
    }
}

/// The id a row of this group at this path has in every survey: the path's own bytes.
pub(super) fn id(group: &str, path: &Path) -> String {
    let key = [b"trim-row-v1\0", group.as_bytes(), b"\0"].concat();
    digest(&[&key[..], path.as_os_str().as_encoded_bytes()].concat())
}
/// The rows of one group, by title.
pub(super) fn group<'a>(survey: &'a Value, id: &str) -> Vec<&'a Value> {
    let groups = survey["groups"].as_array().unwrap();
    let group = groups.iter().find(|group| group["id"] == id);
    group.map_or(vec![], |group| {
        group["rows"].as_array().unwrap().iter().collect()
    })
}
pub(super) fn titles(rows: &[&Value]) -> Vec<String> {
    rows.iter()
        .map(|row| row["title"].as_str().unwrap().to_owned())
        .collect()
}
pub(super) fn choice(cut: &[&str]) -> Choice {
    Choice {
        cut: cut.iter().map(|id| id.to_string()).collect(),
        ..Choice::default()
    }
}
/// A choice that also unlocks these rows.
pub(super) fn unlocking(cut: &[&str], unlock: &[&str]) -> Choice {
    Choice {
        unlock: unlock.iter().map(|id| id.to_string()).collect(),
        ..choice(cut)
    }
}
/// The row of a group whose title ends so.
pub(super) fn row<'a>(survey: &'a Value, id: &str, title: &str) -> &'a Value {
    let rows = group(survey, id);
    let found = rows
        .into_iter()
        .find(|row| row["title"].as_str().unwrap().ends_with(title));
    found.unwrap_or_else(|| panic!("{id}/{title}: {survey}"))
}
