//! Whole runs of the sweep in a temporary home, with the look at open files and the move to the
//! Trash played by the test.
use crate::{
    catalog::Catalog,
    host::Activity,
    scope::Snapshot,
    sweep::{
        Group,
        apply::{self, Hooks},
        look::Look,
        moment::Moment,
        places::{Kind, Places},
        row::{State, row_id},
    },
};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

const HOUR: Duration = Duration::from_secs(3600);

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
    report: PathBuf,
}
impl Fixture {
    /// Two tool caches the inventory found, two caches of applications, a download and a Trash
    /// with a file and a folder in it.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for (name, size) in [
            ("Library/Caches/go-build/aa/object", 20_000),
            ("Library/Caches/pip/http/x", 10_000),
            ("Library/Caches/com.example.player/data.bin", 30_000),
            ("Downloads/notes.txt", 5_000),
            (".Trash/old.txt", 7_000),
            (".Trash/older/inner.txt", 9_000),
        ] {
            let path = home.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![3u8; size]).unwrap();
        }
        let fixture = Self {
            report: home.join("last.json"),
            _dir: dir,
            home,
        };
        fixture.findings(&[]);
        fixture
    }
    fn at(&self, inside: &str) -> PathBuf {
        self.home.join(inside)
    }
    /// The inventory: the two tool caches and these other findings, each `(rule, path, verdict)`.
    fn findings(&self, extra: &[(&str, &str, &str)]) {
        let tools = [
            ("go-mac", "Library/Caches/go-build", "rebuildable"),
            ("pip-mac", "Library/Caches/pip", "rebuildable"),
        ];
        let all = tools.iter().chain(extra).map(|(rule, path, verdict)| {
            json!({"id": rule, "rule": rule, "path": self.at(path), "action": null,
                "verdict": verdict, "group": "packages"})
        });
        let saved = json!({"schema": 1, "scan_id": "s", "roots": [], "projects": [],
            "findings": all.collect::<Vec<_>>()});
        fs::write(&self.report, saved.to_string()).unwrap();
    }
    fn board(&self, look: Result<Activity, String>) -> Vec<Group> {
        let snapshot = Snapshot::load(&self.report, "s").unwrap();
        let catalog = Catalog::load(None).unwrap();
        let places = Places::new(&self.home, false);
        Look::new(&self.home, &snapshot, &places, &catalog, look, false).board(&mut |_| {})
    }
    fn apply(
        &self,
        take: &[String],
        look: &mut dyn FnMut() -> Result<Activity, String>,
        fresh: Duration,
        recycle: &mut dyn FnMut(&Path) -> io::Result<Option<PathBuf>>,
    ) -> Value {
        let hooks = Hooks {
            look,
            recycle,
            fresh,
            docker: super::super::docker::Probe::default(),
        };
        let receipt = apply::run(&self.report, "s", &self.home, false, take, hooks).unwrap();
        serde_json::to_value(receipt).unwrap()
    }
}
fn idle() -> Result<Activity, String> {
    Ok(Activity::fixed(&[]))
}
fn never(_: &Path) -> io::Result<Option<PathBuf>> {
    panic!("nothing here goes to the Trash")
}
/// Looks at open files in turn; after the last one nothing is open.
fn looks(mut seen: Vec<Result<Activity, String>>) -> impl FnMut() -> Result<Activity, String> {
    seen.reverse();
    move || seen.pop().unwrap_or_else(idle)
}

#[cfg(target_os = "macos")]
#[test]
fn the_trash_is_emptied_before_anything_is_moved_into_it_and_only_of_what_was_seen() {
    let fixture = Fixture::new();
    let trash = fixture.at(".Trash");
    let older = fixture
        .board(idle())
        .into_iter()
        .find(|g| g.id == Kind::Trash)
        .unwrap();
    // The row is bound to what this look saw; the run's own look sees the same.
    let bound = older.rows[0].id.clone();
    let older = older.rows[0]
        .seen
        .iter()
        .find(|s| s.name == "older")
        .unwrap()
        .bytes;
    // The Finder's part, played by a move into the fixture's own Trash.
    let mut recycle = |path: &Path| -> io::Result<Option<PathBuf>> {
        assert!(
            !fixture.at(".Trash/older").exists(),
            "the Trash row goes first"
        );
        let to = fixture.at(".Trash").join(path.file_name().unwrap());
        fs::rename(path, &to)?;
        Ok(Some(to))
    };
    // Between the sweep and the run a file arrives in the Trash and another takes the place of
    // one that was there.
    let mut calls = 0;
    let mut look = || {
        calls += 1;
        if calls == 2 {
            fs::write(trash.join("late.txt"), b"late").unwrap();
            fs::write(trash.join("new.txt"), b"new").unwrap();
            fs::rename(trash.join("new.txt"), trash.join("old.txt")).unwrap();
        }
        idle()
    };
    let notes = fixture.at("Downloads/notes.txt");
    let take = [row_id(Kind::Downloads, &notes), bound];
    let receipt = fixture.apply(&take, &mut look, HOUR, &mut recycle);
    assert_eq!(
        receipt["moved"][0]["trash"],
        json!(trash.join("notes.txt")),
        "{receipt}"
    );
    assert_eq!(fs::read(trash.join("notes.txt")).unwrap().len(), 5_000);
    assert_eq!(receipt["emptied"], json!({"count": 1, "bytes": older}));
    assert_eq!(receipt["freed"], json!(older));
    assert!(!trash.join("older").exists());
    assert_eq!(fs::read(trash.join("old.txt")).unwrap(), b"new");
    assert_eq!(fs::read(trash.join("late.txt")).unwrap(), b"late");
    assert!(receipt["kept"].as_array().unwrap().is_empty(), "{receipt}");
}

#[test]
fn a_tool_cache_the_owner_checks_refuse_at_the_moment_is_kept() {
    let fixture = Fixture::new();
    let go = fixture.at("Library/Caches/go-build");
    let mut calls = 0;
    let mut look = || {
        calls += 1;
        if calls == 2 {
            fs::create_dir_all(go.join("backups")).unwrap();
            fs::write(go.join("backups/db.sql"), b"dump").unwrap();
        }
        idle()
    };
    let receipt = fixture.apply(&[row_id(Kind::Tools, &go)], &mut look, HOUR, &mut never);
    let reason = receipt["kept"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("Защищённые данные"), "{reason}");
    assert!(go.join("aa/object").is_file() && receipt["deleted"] == json!([]));
}

#[test]
fn a_file_opened_after_the_sweep_keeps_its_cache() {
    let fixture = Fixture::new();
    let go = fixture.at("Library/Caches/go-build");
    let object = go.join("aa/object");
    let mut look = looks(vec![idle(), Ok(Activity::fixed(&[&object]))]);
    let receipt = fixture.apply(&[row_id(Kind::Tools, &go)], &mut look, HOUR, &mut never);
    let reason = receipt["kept"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("процесс"), "{reason}");
    assert!(object.is_file());
}

#[test]
fn an_old_look_at_open_files_is_taken_again_before_the_next_object() {
    let fixture = Fixture::new();
    let (go, pip) = (
        fixture.at("Library/Caches/go-build"),
        fixture.at("Library/Caches/pip"),
    );
    let take = [row_id(Kind::Tools, &go), row_id(Kind::Tools, &pip)];
    let busy = || Ok(Activity::fixed(&[&pip.join("http/x")]));
    // A look counts as old at once: the third one, before pip, finds it busy.
    let mut look = looks(vec![idle(), idle(), busy()]);
    let receipt = fixture.apply(&take, &mut look, Duration::ZERO, &mut never);
    assert_eq!(receipt["deleted"][0]["path"], json!(go), "{receipt}");
    assert_eq!(receipt["kept"][0]["path"], json!(pip));
    assert!(pip.join("http/x").is_file() && !go.join("aa").exists());
    // Within its age one look serves the run.
    fs::write(go.join("again"), b"x").unwrap();
    let mut look = looks(vec![idle(), idle(), busy()]);
    let receipt = fixture.apply(&take, &mut look, HOUR, &mut never);
    assert_eq!(receipt["deleted"].as_array().unwrap().len(), 2, "{receipt}");
}

#[test]
fn without_a_look_at_open_files_everything_is_held_and_nothing_is_taken() {
    let fixture = Fixture::new();
    let failed = || Err("lsof не ответил".to_owned());
    let groups = fixture.board(failed());
    let all: Vec<_> = groups.iter().flat_map(|g| &g.rows).collect();
    assert!(!all.is_empty());
    for row in &all {
        assert_eq!(row.state, State::Held, "{}", row.name);
        assert!(row.reason.as_deref().unwrap().contains("lsof"));
    }
    let take: Vec<String> = all.iter().map(|row| row.id.clone()).collect();
    let before = fs::read_dir(fixture.at("Library/Caches")).unwrap().count();
    let receipt = fixture.apply(&take, &mut failed.clone(), HOUR, &mut never);
    assert_eq!(receipt["kept"].as_array().unwrap().len(), take.len());
    assert_eq!(receipt["freed"], 0);
    assert!(fixture.at("Library/Caches/go-build/aa/object").is_file());
    assert_eq!(
        fs::read_dir(fixture.at("Library/Caches")).unwrap().count(),
        before
    );
}

#[test]
fn the_last_decision_admits_only_its_own_places_inside_the_home() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    let caches = fixture.at("Library/Caches");
    let player = caches.join("com.example.player");
    fs::create_dir_all(fixture.at("Documents/notes")).unwrap();
    symlink(fixture.at("Documents"), caches.join("linked")).unwrap();
    let snapshot = Snapshot::load(&fixture.report, "s").unwrap();
    let catalog = Catalog::load(None).unwrap();
    let places = Places::new(&fixture.home, false);
    let admit = |seen: Activity, kind: Kind, path: &Path| {
        let mut look = move || Ok::<_, String>(seen.clone());
        let mut moment = Moment::new(&fixture.home, &places, &snapshot, &catalog, &mut look, HOUR);
        moment.admit(kind, path)
    };
    let idle = || Activity::fixed(&[]);
    if cfg!(target_os = "macos") {
        assert!(admit(idle(), Kind::Apps, &player).is_ok());
    }
    let go = caches.join("go-build");
    let busy = Activity::fixed(&[&go.join("aa/object")]);
    assert!(
        admit(busy, Kind::Tools, &go)
            .unwrap_err()
            .contains("процесс")
    );
    // Not directly inside the group's place, inside another place, a link, the home itself,
    // a path no finding names.
    for (kind, path) in [
        (Kind::Apps, player.join("data.bin")),
        (Kind::Logs, player.clone()),
        (Kind::Apps, fixture.at("Documents/notes")),
        (Kind::Apps, caches.join("linked")),
        (Kind::Trash, fixture.home.clone()),
        (Kind::Tools, player.clone()),
        (Kind::Xcode, caches.join("go-build")),
    ] {
        assert!(admit(idle(), kind, &path).is_err(), "{kind:?} {path:?}");
    }
}

#[test]
fn a_failed_look_at_open_files_keeps_the_rest_of_the_run_without_asking_again() {
    let fixture = Fixture::new();
    let (go, pip) = (
        fixture.at("Library/Caches/go-build"),
        fixture.at("Library/Caches/pip"),
    );
    let take = [row_id(Kind::Tools, &go), row_id(Kind::Tools, &pip)];
    let mut asked = 0;
    let mut look = || {
        asked += 1;
        if asked == 1 {
            idle()
        } else {
            Err("lsof не ответил за 12 с".to_owned())
        }
    };
    let receipt = fixture.apply(&take, &mut look, Duration::ZERO, &mut never);
    let kept = receipt["kept"].as_array().unwrap();
    assert_eq!(kept.len(), 2, "{receipt}");
    assert!(
        kept.iter()
            .all(|k| k["reason"] == "lsof не ответил за 12 с")
    );
    assert_eq!(asked, 2, "one look for the sweep, one that failed");
    assert!(go.join("aa/object").is_file() && pip.join("http/x").is_file());
}

#[test]
fn the_last_decision_refuses_what_the_inventory_keeps_or_never_made() {
    let fixture = Fixture::new();
    for inside in [
        "Library/Caches/go-build/keep/db",
        "Library/Logs/Keep/audit.log",
        "Library/Caches/com.example.player/sub/x",
        "Documents/work/thesis.md",
        "Work/app/.svelte-kit/output/x.js",
    ] {
        let path = fixture.at(inside);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }
    fixture.findings(&[
        ("local-db", "Library/Caches/go-build/keep", "protected"),
        ("audit", "Library/Logs/Keep", "protected"),
        (
            "player-data",
            "Library/Caches/com.example.player/sub",
            "review",
        ),
        ("derived", "Documents/work", "review"),
        ("svelte-kit", "Work/app/.svelte-kit", "rebuildable"),
    ]);
    let snapshot = Snapshot::load(&fixture.report, "s").unwrap();
    let catalog = Catalog::load(None).unwrap();
    let places = Places::new(&fixture.home, false);
    let mut look = idle;
    let mut moment = Moment::new(&fixture.home, &places, &snapshot, &catalog, &mut look, HOUR);
    let mut refused =
        |kind: Kind, inside: &str| moment.admit(kind, &fixture.at(inside)).unwrap_err();
    let kept = "оставлен проверке";
    let unknown = "не лежит в месте";
    // Protected data inside a tool cache, and a project rule posing as a tool cache.
    assert!(refused(Kind::Tools, "Library/Caches/go-build").contains(kept));
    assert!(refused(Kind::Tools, "Work/app/.svelte-kit").contains(unknown));
    if cfg!(target_os = "macos") {
        assert!(refused(Kind::Logs, "Library/Logs/Keep").contains(kept));
        assert!(refused(Kind::Apps, "Library/Caches/com.example.player").contains(kept));
        assert!(refused(Kind::Xcode, "Documents/work").contains(unknown));
    }
    assert!(fixture.at("Library/Caches/go-build/keep/db").is_file());
}
