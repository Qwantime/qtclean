//! The owner may send any inventoried object to the Trash. The engine stops only the accidents
//! the owner cannot see: tracked source, a registered project, an open file, a running container.
use crate::{
    cleanup::{self, Outcome},
    disk,
    docker::Containers,
    host::{Activity, git},
    model::digest,
    scope::Snapshot,
    timeline,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

const LISTED: usize = 2000;

#[derive(Serialize)]
pub struct Decision {
    /// Present when the owner can confirm the move as the object stands now.
    token: Option<String>,
    /// Protected data stays until the owner unlocks this one object.
    locked: bool,
    reason: Option<String>,
    cautions: Vec<String>,
}
#[derive(Serialize)]
pub struct Entry {
    name: String,
    path: PathBuf,
    kind: &'static str,
    bytes: u64,
    partial: bool,
    modified: Option<u64>,
    #[serde(flatten)]
    decision: Decision,
}
#[derive(Serialize)]
pub struct Listing {
    entries: Vec<Entry>,
    limited: bool,
}
#[derive(Serialize)]
pub struct Preview {
    path: PathBuf,
    #[serde(flatten)]
    decision: Decision,
}

/// Tracked names directly inside a folder, or `None` outside a Git work tree.
fn tracked_children(dir: &Path) -> io::Result<Option<HashSet<OsString>>> {
    let inside = git(dir, &["rev-parse", "--is-inside-work-tree"])
        .is_ok_and(|reply| reply.output().is_ok_and(|out| out == b"true\n"));
    if !inside {
        return Ok(None);
    }
    let listed = git(
        dir,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--cached",
            "-z",
            "--",
            ".",
        ],
    )?
    .output()?;
    Ok(Some(
        listed
            .split(|b| *b == 0)
            .filter(|path| !path.is_empty())
            .filter_map(|path| {
                let path = Path::new(std::str::from_utf8(path).ok()?);
                Some(path.components().next()?.as_os_str().to_owned())
            })
            .collect(),
    ))
}

/// Git repositories at most five levels inside a folder, found in one bounded walk.
/// A request can name hundreds of folders, so each walk has its own entry budget.
fn repositories(root: &Path, min_depth: usize, budget: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut walk = WalkDir::new(root)
        .min_depth(min_depth)
        .max_depth(5)
        .same_file_system(true)
        .into_iter();
    let mut seen = 0;
    while let Some(item) = walk.next() {
        seen += 1;
        if seen > budget {
            break;
        }
        let Ok(entry) = item else { continue };
        let name = entry.file_name();
        if name != ".git" && name != "node_modules" {
            continue;
        }
        if name == ".git" {
            found.extend(entry.path().parent().map(Path::to_path_buf));
        }
        if entry.file_type().is_dir() {
            walk.skip_current_dir();
        }
    }
    found
}

/// One set of live observations shared by every object in a request.
struct Watch<'a> {
    snapshot: &'a Snapshot,
    home: &'a Path,
    activity: Activity,
    containers: Containers,
}
impl Watch<'_> {
    fn refusal(&self, path: &Path, tracked: bool) -> io::Result<Option<String>> {
        let reason = |text: &str| -> io::Result<Option<String>> { Ok(Some(text.to_owned())) };
        if !disk::physical(path) {
            return reason("Путь изменился или проходит через ссылку.");
        }
        let Ok(relative) = path.strip_prefix(self.home) else {
            return reason("Объект вне домашней папки.");
        };
        if relative.components().count() < 2 {
            return reason("Папка верхнего уровня. Откройте её и выберите части.");
        }
        if relative.starts_with("Library/Containers")
            || relative.starts_with("Library/Group Containers")
            || relative.starts_with(".Trash")
        {
            return reason("Данные приложений macOS очищаются в самих приложениях.");
        }
        if relative.iter().any(|part| part == ".git") {
            return reason("Служебные данные Git остаются на месте.");
        }
        if !self.snapshot.covers(path) && !super::tails::in_zone(relative) {
            return reason("Объект вне проверенной области. Запустите проверку для этой папки.");
        }
        if let Some(root) = self.snapshot.project_within(path) {
            return Ok(Some(format!(
                "Здесь находится проект {}. Для него есть действие «Проект целиком».",
                root.display()
            )));
        }
        if tracked {
            return reason("Здесь есть файлы под контролем Git. Исходный код убирается через Git.");
        }
        if self.activity.uses(path) {
            return reason("Объект использует работающий процесс. Закройте его и повторите.");
        }
        if let Some(name) = self.containers.running_on(path)? {
            return Ok(Some(format!(
                "Объект держит работающий контейнер {name}. Остановите его и повторите."
            )));
        }
        Ok(None)
    }
    fn cautions(&self, path: &Path, repository: Option<&Path>) -> Vec<String> {
        let mut notes = Vec::new();
        if !self.snapshot.covers(path) {
            notes.push(
                "Объект вне папки проекта. Убедитесь, что им не пользуется другое приложение."
                    .into(),
            );
        }
        notes.extend(self.containers.caution(path));
        if let Some(repo) = repository {
            notes.push(format!(
                "Внутри есть репозиторий Git ({}). Его локальные коммиты уйдут в Корзину вместе с папкой.",
                repo.strip_prefix(path).unwrap_or(repo).display()
            ));
        }
        let sharers = self.snapshot.sharers(path);
        if !sharers.is_empty() {
            let names: Vec<_> = sharers.iter().map(|p| p.display().to_string()).collect();
            notes.push(format!(
                "Объект связан с несколькими проектами: {}.",
                names.join(", ")
            ));
        }
        notes
    }
    fn decide(
        &self,
        path: &Path,
        unlock: bool,
        tracked: bool,
        repository: Option<&Path>,
    ) -> io::Result<Decision> {
        if let Some(reason) = self.refusal(path, tracked)? {
            return Ok(Decision {
                token: None,
                locked: false,
                reason: Some(reason),
                cautions: vec![],
            });
        }
        let locked = disk::preserved(path) || self.snapshot.protects(path);
        let cautions = self.cautions(path, repository);
        if locked && !unlock {
            return Ok(Decision {
                token: None,
                locked,
                reason: Some("Защищённые данные. Снимите замок, если решили убрать объект.".into()),
                cautions,
            });
        }
        let facts = (
            "owner-v1",
            &self.snapshot.scan_id,
            path,
            cleanup::metadata_stamp(path)?,
            unlock,
        );
        Ok(Decision {
            token: Some(digest(&serde_json::to_vec(&facts)?)),
            locked,
            reason: None,
            cautions,
        })
    }
    /// A decision for one object with its own Git and repository lookups.
    fn single(&self, path: &Path, unlock: bool) -> io::Result<Decision> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(io::Error::other("Нужен путь к файлу или папке."));
        };
        let tracked = disk::physical(parent)
            && tracked_children(parent)?.is_some_and(|names| names.contains(name));
        let repository = repositories(path, 1, 5_000).into_iter().next();
        self.decide(path, unlock, tracked, repository.as_deref())
    }
    fn contents(&self, dir: &Path) -> io::Result<Listing> {
        if !disk::physical(dir)
            || !dir.is_dir()
            || dir.iter().any(|part| part == ".git")
            || !self.snapshot.covers(dir)
        {
            return Err(io::Error::other(
                "Состав доступен для папки из проверенной области.",
            ));
        }
        let mut children: Vec<PathBuf> = fs::read_dir(dir)?
            .take(LISTED + 1)
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<_>>()?;
        let limited = children.len() > LISTED;
        children.truncate(LISTED);
        let tracked = tracked_children(dir)?.unwrap_or_default();
        // A child that is or holds a repository gets one caution naming the first one found.
        let mut nested: BTreeMap<&std::ffi::OsStr, &Path> = BTreeMap::new();
        let found = repositories(dir, 2, 50_000);
        for repo in &found {
            if let Some(child) = repo.strip_prefix(dir).ok().and_then(|r| r.iter().next()) {
                nested.entry(child).or_insert(repo);
            }
        }
        let members: Vec<&Path> = children.iter().map(PathBuf::as_path).collect();
        let mut entries = Vec::new();
        for (path, (bytes, partial)) in disk::measure_group(dir, &members) {
            let Some(name) = path.file_name() else {
                continue;
            };
            let meta = fs::symlink_metadata(path)?;
            let repository = nested.get(name).copied();
            entries.push(Entry {
                name: name.to_string_lossy().into_owned(),
                path: path.to_path_buf(),
                kind: if meta.is_symlink() {
                    "link"
                } else if meta.is_dir() {
                    "directory"
                } else {
                    "file"
                },
                bytes,
                partial,
                modified: timeline::changed(path),
                decision: self.decide(path, false, tracked.contains(name), repository)?,
            });
        }
        entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Ok(Listing { entries, limited })
    }
    #[cfg(any(target_os = "macos", test))]
    fn recycle(
        &self,
        path: &Path,
        unlock: bool,
        token: &str,
        recycler: impl FnOnce(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<Outcome> {
        let decision = self.single(path, unlock)?;
        match decision.token {
            Some(current) if current == token => {
                Ok(Outcome::single(path.to_path_buf(), recycler(path)?))
            }
            Some(_) => Err(io::Error::other(
                "Объект изменился после выбора. Обновите список.",
            )),
            None => Err(io::Error::other(
                decision
                    .reason
                    .unwrap_or_else(|| "Объект недоступен.".into()),
            )),
        }
    }
}

fn observe<'a>(snapshot: &'a Snapshot, home: &'a Path) -> io::Result<Watch<'a>> {
    Ok(Watch {
        snapshot,
        home,
        activity: Activity::observe()?,
        containers: Containers::observe()?,
    })
}

#[derive(Serialize)]
pub struct Tails {
    identifiers: Vec<String>,
    hits: Vec<Tail>,
}
#[derive(Serialize)]
struct Tail {
    #[serde(flatten)]
    hit: super::tails::Hit,
    #[serde(flatten)]
    decision: Decision,
}
/// Leftovers named after the project in standard per-user locations, each with its decision.
pub fn tails(report: &Path, scan: &str, project: &str, home: &Path) -> io::Result<Tails> {
    let snapshot = Snapshot::load(report, scan)?;
    let identifiers = super::tails::identifiers(&snapshot.project(project)?.path);
    let watch = observe(&snapshot, home)?;
    let hits = super::tails::search(home, &identifiers)
        .into_iter()
        .map(|hit| {
            Ok(Tail {
                decision: watch.single(&hit.path, false)?,
                hit,
            })
        })
        .collect::<io::Result<_>>()?;
    Ok(Tails { identifiers, hits })
}

/// Children of an inventoried folder with sizes and the owner's option for each.
pub fn contents(report: &Path, scan: &str, dir: &Path, home: &Path) -> io::Result<Listing> {
    let snapshot = Snapshot::load(report, scan)?;
    observe(&snapshot, home)?.contents(dir)
}

pub fn preview(
    report: &Path,
    scan: &str,
    paths: &[PathBuf],
    home: &Path,
    unlock: bool,
) -> io::Result<Vec<Preview>> {
    let snapshot = Snapshot::load(report, scan)?;
    let watch = observe(&snapshot, home)?;
    paths
        .iter()
        .map(|path| {
            Ok(Preview {
                path: path.clone(),
                decision: watch.single(path, unlock)?,
            })
        })
        .collect()
}

pub fn recycle(
    report: &Path,
    scan: &str,
    path: &Path,
    home: &Path,
    unlock: bool,
    token: &str,
) -> io::Result<Outcome> {
    #[cfg(target_os = "macos")]
    {
        let snapshot = Snapshot::load(report, scan)?;
        observe(&snapshot, home)?.recycle(path, unlock, token, cleanup::mac_trash)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (report, scan, path, home, unlock, token);
        Err(io::Error::other(
            "Системная Корзина пока доступна на macOS.",
        ))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fixture {
        _dir: tempfile::TempDir,
        home: PathBuf,
        project: PathBuf,
        report: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().canonicalize().unwrap();
            let project = home.join("Work/atlas");
            for folder in [
                ".runtime/cache",
                ".runtime/local-backups",
                ".runtime/vendor/tool",
                "src",
            ] {
                fs::create_dir_all(project.join(folder)).unwrap();
            }
            fs::write(project.join(".runtime/cache/blob"), vec![7u8; 1 << 20]).unwrap();
            fs::write(project.join(".runtime/local-backups/db.sql"), b"dump").unwrap();
            fs::write(project.join(".runtime/dump.log"), b"log").unwrap();
            fs::write(project.join(".gitignore"), ".runtime/\n").unwrap();
            fs::write(project.join("src/main.rs"), b"fn main() {}").unwrap();
            for args in [
                &["init", "-q"][..],
                &["add", "."],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "commit",
                    "-qm",
                    "base",
                ],
            ] {
                assert!(git(&project, args).unwrap().success());
            }
            assert!(
                git(&project.join(".runtime/vendor/tool"), &["init", "-q"])
                    .unwrap()
                    .success()
            );
            let id = |path: &Path| digest(path.as_os_str().as_encoded_bytes());
            let finding = |rule: &str, path: PathBuf, verdict: &str| json!({"id": rule, "rule": rule, "path": path, "action": null, "verdict": verdict});
            let report = home.join("last.json");
            let saved = json!({
                "schema": 1, "scan_id": "scan-1", "roots": [home.join("Work")],
                "projects": [{"id": id(&project), "path": project, "links": [
                    {"finding_id": "workspace-runtime", "relation": "directory"}]}],
                "findings": [
                    finding("workspace-runtime", project.join(".runtime"), "review"),
                    finding("runtime-backups", project.join(".runtime/local-backups"), "protected"),
                ],
            });
            fs::write(&report, serde_json::to_vec(&saved).unwrap()).unwrap();
            Self {
                _dir: dir,
                home,
                project,
                report,
            }
        }
        fn snapshot(&self) -> Snapshot {
            Snapshot::load(&self.report, "scan-1").unwrap()
        }
        fn watch<'a>(&'a self, snapshot: &'a Snapshot, busy: &[&Path]) -> Watch<'a> {
            Watch {
                snapshot,
                home: &self.home,
                activity: Activity::fixed(busy),
                containers: Containers::Absent,
            }
        }
    }

    #[test]
    fn listing_offers_ignored_leftovers_and_locks_protected_data() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let listing = watch.contents(&fixture.project.join(".runtime")).unwrap();
        let entry = |name: &str| listing.entries.iter().find(|e| e.name == name).unwrap();
        assert_eq!(listing.entries[0].name, "cache");
        assert!(entry("cache").bytes >= 1 << 20 && !entry("cache").partial);
        assert!(entry("cache").decision.token.is_some());
        assert!(entry("dump.log").decision.token.is_some());
        let backups = &entry("local-backups").decision;
        assert!(backups.locked && backups.token.is_none());
        let vendor = &entry("vendor").decision;
        assert!(vendor.token.is_some());
        assert!(
            vendor
                .cautions
                .iter()
                .any(|note| note.contains("vendor/tool") || note.contains("tool"))
        );

        let root = watch.contents(&fixture.project).unwrap();
        let source = root.entries.iter().find(|e| e.name == "src").unwrap();
        assert!(source.decision.token.is_none());
        assert!(source.decision.reason.as_ref().unwrap().contains("Git"));
        let parent = root.entries.iter().find(|e| e.name == ".runtime").unwrap();
        assert!(
            parent.decision.locked,
            "a folder that holds protected data is locked"
        );
    }

    #[test]
    fn a_move_needs_the_current_token_and_an_idle_object() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let cache = fixture.project.join(".runtime/cache");
        let watch = fixture.watch(&snapshot, &[]);
        let token = watch.single(&cache, false).unwrap().token.unwrap();

        let busy = fixture.watch(&snapshot, &[&cache.join("blob")]);
        assert!(busy.single(&cache, false).unwrap().token.is_none());
        assert!(
            busy.recycle(&cache, false, &token, |_| panic!("busy object moved"))
                .is_err()
        );

        assert!(
            watch
                .recycle(&cache, false, "stale", |_| panic!("stale token moved"))
                .is_err()
        );
        fs::write(cache.join("new"), b"x").unwrap();
        assert!(
            watch
                .recycle(&cache, false, &token, |_| panic!("changed object moved"))
                .is_err()
        );

        let token = watch.single(&cache, false).unwrap().token.unwrap();
        let outcome = watch
            .recycle(&cache, false, &token, |path| {
                assert_eq!(path, cache);
                Ok(Some(PathBuf::from("/trash/cache")))
            })
            .unwrap();
        let moved = serde_json::to_value(&outcome).unwrap();
        assert_eq!(moved["moved"][0]["trash"], "/trash/cache");
    }

    #[test]
    fn protected_data_moves_only_after_an_unlock_for_that_object() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let backups = fixture.project.join(".runtime/local-backups");
        let locked = watch.single(&backups, false).unwrap();
        assert!(locked.locked && locked.token.is_none());
        let unlocked = watch.single(&backups, true).unwrap().token.unwrap();
        assert!(
            watch
                .recycle(&backups, false, &unlocked, |_| panic!("lock bypassed"))
                .is_err()
        );
        watch
            .recycle(&backups, true, &unlocked, |_| Ok(None))
            .unwrap();
    }

    #[test]
    fn source_projects_and_foreign_paths_are_refused() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let refused = |path: &Path| watch.single(path, true).unwrap().token.is_none();
        assert!(refused(&fixture.project));
        assert!(refused(&fixture.home.join("Work")));
        assert!(refused(&fixture.project.join("src")));
        assert!(refused(&fixture.project.join("src/main.rs")));
        assert!(refused(&fixture.project.join(".git/objects")));
        let outside = fixture.home.join("Documents/notes");
        fs::create_dir_all(&outside).unwrap();
        assert!(refused(&outside));
        let support = fixture.home.join("Library/Application Support/Atlas");
        fs::create_dir_all(support.join("db")).unwrap();
        let tail = watch.single(&support, false).unwrap();
        assert!(tail.token.is_some() && tail.cautions[0].contains("вне папки проекта"));
        assert!(refused(&support.join("db")));
        assert!(refused(&fixture.home.join("Library/Application Support")));
        let link = fixture.project.join(".runtime/link");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(refused(&link));
    }

    #[test]
    fn a_running_container_blocks_and_a_stopped_one_only_warns() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let cache = fixture.project.join(".runtime/cache");
        let container = |state: &str| {
            Containers::Listed(
                json!([{"Names": ["/atlas-db-1"], "State": state, "Labels": {},
                "Mounts": [{"Type": "bind", "Source": fixture.project.join(".runtime")}]}]),
            )
        };
        let mut watch = fixture.watch(&snapshot, &[]);
        watch.containers = container("running");
        let held = watch.single(&cache, false).unwrap();
        assert!(held.token.is_none() && held.reason.unwrap().contains("atlas-db-1"));
        watch.containers = container("exited");
        let idle = watch.single(&cache, false).unwrap();
        assert!(idle.token.is_some());
        assert!(idle.cautions.iter().any(|note| note.contains("atlas-db-1")));
        watch.containers = Containers::Stopped;
        let unknown = watch.single(&cache, false).unwrap();
        assert!(unknown.token.is_some() && unknown.cautions.is_empty());
    }
}
