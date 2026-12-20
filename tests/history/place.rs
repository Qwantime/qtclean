//! A test's own folder for the Git store tests: projects under a home of its own, servers,
//! the app's folder and, where restic is installed, an archive. Git runs without the owner's
//! global or system settings.
use qtclean::{history, vault};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::{Duration, SystemTime},
};
use tempfile::TempDir;

pub const LABEL: &str = "История Git до обрезки";
pub const NOWHERE: &str = "Истории нет ни на сервере, ни в архиве";
pub const LIFT: &str = "Отправьте ветки на сервер или настройте архив";

pub struct Place {
    _dir: TempDir,
    pub root: PathBuf,
}
impl Place {
    pub fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("home/Work")).unwrap();
        Self { _dir: dir, root }
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    /// A project folder two levels under the test's home, as the inventory expects one.
    pub fn project(&self, name: &str) -> PathBuf {
        self.path(&format!("home/Work/{name}"))
    }
    pub fn config(&self) -> PathBuf {
        self.path("app")
    }
    /// The server of one project: a bare repository with objects of its own.
    pub fn server(&self, name: &str) -> PathBuf {
        self.path(&format!("servers/{name}.git"))
    }
    /// Git as the owner runs it, minus the owner's settings: no global or system
    /// configuration, the test's home, a fixed author, no hooks and no automatic packing.
    pub fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        let mut command = Command::new("git");
        for inherited in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
        ] {
            command.env_remove(inherited);
        }
        command
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("HOME", self.path("home"))
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args([
                "-c",
                "advice.detachedHead=false",
                "-c",
                "protocol.file.allow=always",
            ])
            .args(args)
            .output()
            .unwrap()
    }
    pub fn git(&self, cwd: &Path, args: &[&str]) -> String {
        let out = self.run(cwd, args);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?}: {said}");
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }
    pub fn commit(&self, root: &Path, file: &str, text: &str) -> String {
        fs::write(root.join(file), text).unwrap();
        self.git(root, &["add", file]);
        self.git(root, &["commit", "-q", "-m", &format!("{file}: {text}")]);
        self.git(root, &["rev-parse", "HEAD"])
    }
    /// A repository with `commits` commits on main and no remote.
    pub fn alone(&self, name: &str, commits: usize) -> PathBuf {
        let root = self.project(name);
        fs::create_dir_all(&root).unwrap();
        self.git(&root, &["init", "-q"]);
        for n in 0..commits {
            self.commit(&root, "notes.txt", &format!("line {n}"));
        }
        root
    }
    /// The same, with everything pushed to the project's server as origin.
    pub fn pushed(&self, name: &str, commits: usize) -> PathBuf {
        let server = self.server(name);
        self.git(&self.root, &["init", "-q", "--bare", text(&server)]);
        let root = self.alone(name, commits);
        self.git(&root, &["remote", "add", "origin", text(&server)]);
        self.git(&root, &["push", "-q", "-u", "origin", "main"]);
        root
    }
    pub fn count(&self, root: &Path, what: &str) -> u64 {
        let counted = self.git(root, &["rev-list", "--count", what]);
        counted.parse().unwrap()
    }
    pub fn look(&self, root: &Path) -> Value {
        self.look_at(root, history::Depth::Full)
    }
    pub fn look_at(&self, root: &Path, depth: history::Depth) -> Value {
        let store = history::look(root, &self.config(), depth, &[])
            .unwrap()
            .unwrap();
        serde_json::to_value(store).unwrap()
    }
    /// The cut as the trim plan runs it, with no other project of the inventory, the history
    /// kept on the server as the owner was told.
    pub fn shallow(&self, root: &Path) -> io::Result<history::Cut> {
        self.shallow_by(root, history::Way::Remote)
    }
    /// The same, with the history kept the way the owner was told.
    pub fn shallow_by(&self, root: &Path, way: history::Way) -> io::Result<history::Cut> {
        history::shallow(root, &self.config(), &[], way, &mut Vec::new())
    }
    pub fn restore(&self, root: &Path) -> io::Result<history::Restored> {
        history::restore(root, &self.config(), &mut Vec::new())
    }
    /// A cut keeps whatever was written in the second it started. Waiting until that second
    /// has passed lets the history written so far go.
    pub fn settle(&self) {
        thread::sleep(Duration::from_millis(1100));
    }
    /// Dates the newest pack a second ahead, as a pack written in the second a cut starts.
    pub fn pack_just_written(&self, root: &Path) {
        let packs = fs::read_dir(root.join(".git/objects/pack")).unwrap();
        let packs = packs.map(|entry| entry.unwrap().path());
        let packs = packs.filter(|path| path.extension().is_some_and(|ext| ext == "pack"));
        let newest = packs.max_by_key(|path| fs::metadata(path).unwrap().modified().unwrap());
        let ahead = SystemTime::now() + Duration::from_secs(1);
        fs::File::open(newest.unwrap())
            .unwrap()
            .set_modified(ahead)
            .unwrap();
    }
    pub fn exists(&self, root: &Path, id: &str) -> bool {
        self.run(root, &["cat-file", "-e", id]).status.success()
    }
    pub fn note(&self, root: &Path) -> Value {
        let note = fs::read(root.join(".git/qtclean-history.json")).unwrap();
        serde_json::from_slice(&note).unwrap()
    }
    /// The archive set up in the test's folder. `false`, with the vault tests' note, when
    /// restic is absent.
    pub fn archive(&self) -> bool {
        // SAFETY: the one test in this file that runs restic sets this once, to its own
        // folder, before it starts restic. The other tests never start restic.
        unsafe { std::env::set_var("RESTIC_CACHE_DIR", self.path("cache")) };
        let status = serde_json::to_value(vault::status(&self.config()).unwrap()).unwrap();
        if status["restic"]["found"] != true {
            eprintln!("restic не установлен: проверка пропущена");
            return false;
        }
        let repo = self.path("archive");
        let (none, auto) = (vault::Password::None, vault::Compression::Auto);
        vault::setup(&self.config(), text(&repo), none, auto, &mut io::empty()).unwrap();
        true
    }
    /// Settings of an archive that is not there: configured, never reachable.
    pub fn archive_elsewhere(&self) {
        fs::create_dir_all(self.config()).unwrap();
        let settings = json!({"repo": self.path("no archive here"), "password": "none"});
        fs::write(self.config().join("vault.json"), settings.to_string()).unwrap();
    }
}

/// A process that works in a folder and is not the test's own: its shell has exited, so its
/// parent is the system's.
pub struct Idle(i32);
impl Idle {
    pub fn in_folder(folder: &Path) -> Self {
        let out = Command::new("/bin/sh")
            .args(["-c", "sleep 120 >/dev/null 2>&1 & echo $!"])
            .current_dir(folder)
            .output()
            .unwrap();
        Self(
            String::from_utf8(out.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap(),
        )
    }
}
impl Drop for Idle {
    fn drop(&mut self) {
        unsafe { libc::kill(self.0, libc::SIGKILL) };
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}
pub fn pick(document: &Value, keys: &[&str]) -> Value {
    keys.iter().map(|key| document[*key].clone()).collect()
}
pub fn refused(reason: &str, lift: &str) -> Value {
    json!({"refused": reason, "lift": lift})
}
/// What QtClean leaves in the Git directory: the boundary, the note, the bundle's folder and
/// the boundary set aside by a restore.
pub fn traces(root: &Path) -> [bool; 4] {
    let git = root.join(".git");
    let names = [
        "shallow",
        "qtclean-history.json",
        "qtclean-history",
        "shallow.qtclean",
    ];
    names.map(|name| git.join(name).exists())
}
/// Every line of progress is one JSON object in the vault's shape.
pub fn progress_is_json(progress: &[u8]) {
    for line in String::from_utf8_lossy(progress).lines() {
        let step: Value = serde_json::from_str(line).unwrap();
        let shaped = step["progress"].is_string() && step["bytes_done"].is_u64();
        assert!(shaped, "{line}");
    }
}
/// The working files of a checkout, `.git` aside, with their content.
pub fn files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}
