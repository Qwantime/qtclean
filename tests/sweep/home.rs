//! A temporary home with the ordinary junk of a Mac in it, and the engine run against it.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

pub const ORDER: [&str; 10] = [
    "tools",
    "apps",
    "browsers",
    "logs",
    "xcode",
    "installers",
    "downloads",
    "mail",
    "screenshots",
    "trash",
];

pub struct Home {
    _dir: TempDir,
    pub home: PathBuf,
    report: PathBuf,
}
impl Home {
    /// Caches of applications, a cache file, a browser's cache, logs, a cache the inventory
    /// found, downloads, a desktop with screenshots and one entry in the Trash.
    pub fn new() -> Self {
        let home = Self::bare();
        let files: [(&str, usize); 16] = [
            ("Library/Caches/com.example.player/data.bin", 300_000),
            ("Library/Caches/com.example.player/sub/more.bin", 100_000),
            ("Library/Caches/com.apple.example/state", 10_000),
            ("Library/Caches/CloudKit/records", 10_000),
            ("Library/Caches/loose.cache", 40_000),
            ("Library/Caches/Google/Chrome/Default/Cache/data_1", 50_000),
            ("Library/Caches/go-build/aa/object", 200_000),
            ("Library/Logs/Example/today.log", 20_000),
            ("Library/Logs/app.log", 8_000),
            ("Downloads/Example.dmg", 120_000),
            ("Downloads/Setup.pkg", 60_000),
            ("Downloads/notes.txt", 5_000),
            ("Desktop/Screenshot 2026-12-01 at 10.00.00.png", 30_000),
            ("Desktop/Снимок экрана 2026-12-02 в 11.00.00.png", 30_000),
            ("Desktop/plan.txt", 1_000),
            (".Trash/old.txt", 70_000),
        ];
        for (name, size) in files {
            home.file(name, size);
        }
        let go = home.path("Library/Caches/go-build");
        home.report(&[finding("go-mac", &go, "rebuildable")]);
        home
    }
    /// An empty home with an empty inventory.
    pub fn bare() -> Self {
        let dir = TempDir::new().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let report = home.join("last.json");
        let made = Self {
            _dir: dir,
            home,
            report,
        };
        made.report(&[]);
        made
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.home.join(name)
    }
    pub fn file(&self, name: &str, size: usize) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![7u8; size]).unwrap();
        path
    }
    /// The saved inventory, with these findings.
    pub fn report(&self, findings: &[Value]) {
        self.report_beside(findings, &[]);
    }
    /// The saved inventory, with these findings and the roots it found and does not offer.
    pub fn report_beside(&self, findings: &[Value], unlisted: &[&Path]) {
        let saved = json!({
            "schema": 1, "scan_id": "scan-1", "roots": [self.home.join("Work")], "projects": [],
            "unlisted": unlisted, "findings": findings,
        });
        fs::write(&self.report, saved.to_string()).unwrap();
    }
    fn run(&self, command: &str, flags: &[&str], input: &str) -> Output {
        let mut engine = Command::new(env!("CARGO_BIN_EXE_qtclean"));
        engine
            .env("HOME", &self.home)
            .args([command, "--report"])
            .arg(&self.report)
            .args(["--scan", "scan-1"])
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = engine.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{said}");
        out
    }
    /// The sweep and its progress lines.
    pub fn sweep(&self) -> (Value, Vec<Value>) {
        self.look(&[])
    }
    /// The sweep that reads nothing macOS would ask the owner about.
    pub fn sweep_quiet(&self) -> (Value, Vec<Value>) {
        self.look(&["--quiet"])
    }
    fn look(&self, flags: &[&str]) -> (Value, Vec<Value>) {
        let out = self.run("sweep", flags, "");
        let progress = String::from_utf8(out.stderr).unwrap();
        let lines = progress.lines().map(|line| {
            serde_json::from_str(line).unwrap_or_else(|_| panic!("not one JSON line: {line}"))
        });
        let sweep = serde_json::from_slice(&out.stdout).unwrap();
        (sweep, lines.collect())
    }
    pub fn apply(&self, ids: &[&str]) -> Value {
        self.take(ids, &[])
    }
    pub fn apply_quiet(&self, ids: &[&str]) -> Value {
        self.take(ids, &["--quiet"])
    }
    fn take(&self, ids: &[&str], flags: &[&str]) -> Value {
        let out = self.run("sweep-apply", flags, &json!({ "take": ids }).to_string());
        serde_json::from_slice(&out.stdout).unwrap()
    }
    /// Takes away and gives back the right to read a folder, as macOS does to a process
    /// without Full Disk Access.
    pub fn close(&self, name: &str) {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::Permissions::from_mode(0o000);
        fs::set_permissions(self.path(name), mode).unwrap();
    }
    /// Where this home's macOS saves screenshots, as its preferences file says.
    pub fn screenshots_at(&self, location: &str) {
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>location</key><string>{location}</string></dict></plist>
"#
        );
        let file = self.path("Library/Preferences/com.apple.screencapture.plist");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, plist).unwrap();
    }
    pub fn open(&self, name: &str) {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(self.path(name), mode).unwrap();
    }
}

pub fn finding(rule: &str, path: &Path, verdict: &str) -> Value {
    json!({"id": rule, "rule": rule, "path": path, "action": null, "verdict": verdict,
        "group": "packages"})
}
pub fn group<'a>(sweep: &'a Value, id: &str) -> &'a Value {
    let groups = sweep["groups"].as_array().unwrap();
    groups.iter().find(|g| g["id"] == id).unwrap()
}
pub fn rows<'a>(sweep: &'a Value, id: &str) -> &'a Vec<Value> {
    group(sweep, id)["rows"].as_array().unwrap()
}
pub fn row<'a>(sweep: &'a Value, id: &str, name: &str) -> &'a Value {
    let found = rows(sweep, id).iter().find(|r| r["name"] == name);
    found.unwrap_or_else(|| panic!("no {name} in {id}: {:?}", rows(sweep, id)))
}
pub fn names(sweep: &Value, id: &str) -> Vec<String> {
    let mut all: Vec<String> = rows(sweep, id)
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_owned())
        .collect();
    all.sort();
    all
}
pub fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}
pub fn row_id(group: &str, path: &Path) -> String {
    let seed = json!(["sweep-row-v1", group, path]).to_string();
    qtclean::model::hex(Sha256::digest(seed))
}
/// Every entry under a folder with its size, to show that nothing changed.
pub fn tree(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut all: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.path().to_owned(), entry.metadata().unwrap().len())
        })
        .collect();
    all.sort();
    all
}
