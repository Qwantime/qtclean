//! The owner may send any inventoried object to the Trash. The engine stops only the accidents
//! the owner cannot see: tracked source, a registered project, an open file, a running container.
use crate::{
    cleanup::{self, Outcome},
    disk::{self, Bounds},
    docker::Containers,
    host::{Activity, each, git},
    model::digest,
    scope::Snapshot,
    timeline,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use walkdir::WalkDir;

const LISTED: usize = 2000;

#[derive(Serialize)]
pub struct Decision {
    /// Present when the owner can confirm the move as the object stands now.
    pub(super) token: Option<String>,
    /// Protected data stays until the owner unlocks this one object.
    pub(super) locked: bool,
    pub(super) reason: Option<String>,
    pub(super) cautions: Vec<String>,
    /// Whether Git tracks the object, when Git was asked.
    #[serde(skip)]
    pub(super) tracked: Option<bool>,
    /// Git repositories of their own that the walk inside the object met.
    #[serde(skip)]
    pub(super) repositories: Vec<PathBuf>,
}
impl Decision {
    /// The decision with the repository a walk met inside the object.
    fn found(mut self, repository: Option<&&Path>) -> Self {
        self.repositories
            .extend(repository.map(|path| path.to_path_buf()));
        self
    }
    /// In a list one unreadable object is a refusal for that object, not a failed request.
    fn or_refused(result: io::Result<Self>) -> Self {
        result.unwrap_or_else(|error| Self::refused(error.to_string()))
    }
    fn refused(reason: String) -> Self {
        Self {
            token: None,
            locked: false,
            reason: Some(reason),
            cautions: vec![],
            tracked: None,
            repositories: vec![],
        }
    }
}
#[derive(Serialize)]
pub struct Entry {
    name: String,
    pub(super) path: PathBuf,
    kind: &'static str,
    pub(super) bytes: u64,
    pub(super) partial: bool,
    pub(super) modified: Option<u64>,
    #[serde(flatten)]
    pub(super) decision: Decision,
}
#[derive(Serialize)]
pub struct Listing {
    pub(super) entries: Vec<Entry>,
    pub(super) limited: bool,
}
#[derive(Serialize)]
pub struct Preview {
    path: PathBuf,
    #[serde(flatten)]
    decision: Decision,
}

/// A file's identity survives the spelling differences of a case-insensitive, normalizing
/// volume, where the index and the disk can name one entry in two ways.
#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}
#[cfg(not(unix))]
fn identity(_: &Path) -> Option<(u64, u64)> {
    None
}

/// Identities of the tracked entries directly inside a folder, or `None` when no repository
/// encloses it. Under a repository every Git failure is an error and never means "untracked".
fn tracked_children(dir: &Path) -> io::Result<Option<HashSet<(u64, u64)>>> {
    if !dir
        .ancestors()
        .any(|above| fs::symlink_metadata(above.join(".git")).is_ok())
    {
        return Ok(None);
    }
    if git(dir, &["rev-parse", "--is-inside-work-tree"])?.output()? != b"true\n" {
        return Err(io::Error::other(
            "Git не подтвердил рабочую копию. Объекты рядом с ней остаются на месте.",
        ));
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
    let names: HashSet<&std::ffi::OsStr> = listed
        .split(|b| *b == 0)
        .filter_map(|path| {
            let path = Path::new(std::str::from_utf8(path).ok()?);
            Some(path.components().next()?.as_os_str())
        })
        .collect();
    Ok(Some(
        names
            .into_iter()
            .filter_map(|name| identity(&dir.join(name)))
            .collect(),
    ))
}
/// Without a readable identity the object counts as tracked.
fn is_tracked(tracked: &HashSet<(u64, u64)>, path: &Path) -> bool {
    identity(path).is_none_or(|id| tracked.contains(&id))
}

/// Whether Git tracks this very entry. Outside a repository nothing is tracked.
pub(crate) fn tracked(path: &Path) -> io::Result<bool> {
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    Ok(tracked_children(parent)?.is_some_and(|ids| is_tracked(&ids, path)))
}

/// A Git directory under any name, such as the `.bare` of a worktree layout.
fn git_directory(dir: &Path) -> bool {
    dir.join("HEAD").is_file() && dir.join("objects").is_dir() && dir.join("refs").is_dir()
}

/// What one bounded walk finds at most five levels inside a folder. A request can name
/// hundreds of folders, so each walk has its own entry budget.
#[derive(Default)]
struct Inside {
    repositories: Vec<PathBuf>,
    /// Folders with a protected name, such as `backups`, that no rule has catalogued.
    preserved: Vec<PathBuf>,
}
impl Inside {
    /// Repositories and preserved folders down to five levels below `root`, `skipped` not
    /// entered.
    fn walk(root: &Path, min_depth: usize, budget: usize, skipped: &[PathBuf]) -> Self {
        let mut found = Self::default();
        let skipped: HashSet<&Path> = skipped.iter().map(PathBuf::as_path).collect();
        let mut walk = WalkDir::new(root)
            .min_depth(min_depth)
            .max_depth(5)
            .same_file_system(true)
            .into_iter()
            .filter_entry(|entry| !skipped.contains(entry.path()));
        let mut seen = 0;
        while let Some(item) = walk.next() {
            seen += 1;
            if seen > budget {
                break;
            }
            let Ok(entry) = item else { continue };
            let name = entry.file_name();
            let folder = entry.file_type().is_dir();
            if name == ".git" {
                found
                    .repositories
                    .extend(entry.path().parent().map(Path::to_path_buf));
            } else if folder && disk::preserved(Path::new(name)) {
                found.preserved.push(entry.path().to_path_buf());
            } else if name != "node_modules" {
                continue;
            }
            if folder {
                walk.skip_current_dir();
            }
        }
        found
    }
    /// The first hit under each direct child of `dir`.
    fn by_child<'a>(dir: &Path, hits: &'a [PathBuf]) -> BTreeMap<&'a std::ffi::OsStr, &'a Path> {
        let mut children = BTreeMap::new();
        for hit in hits {
            if let Some(child) = hit.strip_prefix(dir).ok().and_then(|r| r.iter().next()) {
                children.entry(child).or_insert(hit.as_path());
            }
        }
        children
    }
}

/// One set of live observations shared by every object in a request.
pub(super) struct Watch<'a> {
    snapshot: &'a Snapshot,
    home: &'a Path,
    activity: Activity,
    containers: Containers,
}
impl<'a> Watch<'a> {
    /// A watch over fixed observations, for tests of the operations built on it.
    #[cfg(test)]
    pub(super) fn fixed(
        snapshot: &'a Snapshot,
        home: &'a Path,
        activity: Activity,
        containers: Containers,
    ) -> Self {
        Self {
            snapshot,
            home,
            activity,
            containers,
        }
    }
    /// The open files and working folders this watch saw.
    pub(super) fn activity(&self) -> &Activity {
        &self.activity
    }
}
impl Watch<'_> {
    /// Limits that need no live observation.
    fn bounds(&self, path: &Path) -> Option<String> {
        let reason = |text: &str| Some(text.to_owned());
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
        if relative.iter().any(|part| part == ".git")
            || path
                .ancestors()
                .take_while(|above| *above != self.home)
                .any(git_directory)
        {
            return reason("Служебные данные Git остаются на месте.");
        }
        if let Some(theirs) = self.snapshot.unlisted_above(path) {
            return Some(super::scope::not_theirs(theirs));
        }
        if !self.snapshot.covers(path) && !super::tails::in_zone(relative) {
            return reason("Объект вне проверенной области. Запустите проверку для этой папки.");
        }
        if let Some(root) = self.snapshot.project_within(path) {
            return Some(format!(
                "Здесь находится проект {}. Для него есть действие «Проект целиком».",
                root.display()
            ));
        }
        if fs::symlink_metadata(path.join(".git")).is_ok() {
            return reason("Это рабочая копия Git. Она убирается через Git.");
        }
        if let Some(checkout) = self.snapshot.worktree_within(path) {
            return Some(format!(
                "Здесь находится рабочая копия Git {}. Она убирается через Git.",
                checkout.display()
            ));
        }
        None
    }
    fn refusal(&self, path: &Path, tracked: bool) -> io::Result<Option<String>> {
        let reason = |text: &str| -> io::Result<Option<String>> { Ok(Some(text.to_owned())) };
        if let Some(limit) = self.bounds(path) {
            return Ok(Some(limit));
        }
        if tracked {
            return reason("Здесь есть файлы под контролем Git. Исходный код убирается через Git.");
        }
        if let Some(busy) = self.activity.busy(path) {
            return Ok(Some(busy));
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
    /// In a project without Git, a part of its root that no rule recognized may be the only
    /// copy of the source. `versioned` says whether a repository encloses the root.
    fn sole_source(&self, path: &Path, versioned: bool) -> bool {
        !versioned
            && path
                .parent()
                .is_some_and(|root| self.snapshot.project_root(root))
            && !self.snapshot.catalogued(path)
    }
    fn decide(
        &self,
        path: &Path,
        unlock: bool,
        tracked: bool,
        repository: Option<&Path>,
        guarded: bool,
        sole: bool,
    ) -> io::Result<Decision> {
        if let Some(reason) = self.refusal(path, tracked)? {
            return Ok(Decision::refused(reason));
        }
        let locked = guarded || sole || disk::preserved(path) || self.snapshot.protects(path);
        let mut cautions = self.cautions(path, repository);
        if sole {
            cautions.push("В проекте нет Git: здесь могут быть единственные исходники.".into());
        }
        if locked && !unlock {
            return Ok(Decision {
                token: None,
                locked,
                reason: Some("Защищённые данные. Снимите замок, если решили убрать объект.".into()),
                cautions,
                tracked: Some(tracked),
                repositories: vec![],
            });
        }
        // Bound to what the report says about ownership, not to one scan: a refresh that
        // found the same things at the same places leaves the owner's choice standing.
        let facts = (
            "owner-v2",
            &self.snapshot.shape,
            path,
            cleanup::metadata_stamp(path)?,
            unlock,
        );
        Ok(Decision {
            token: Some(digest(&serde_json::to_vec(&facts)?)),
            locked,
            reason: None,
            cautions,
            tracked: Some(tracked),
            repositories: vec![],
        })
    }
    /// A decision for one object with its own Git and content lookups.
    fn single(&self, path: &Path, unlock: bool) -> io::Result<Decision> {
        // Git is asked only about a path that passed the static limits.
        if let Some(limit) = self.bounds(path) {
            return Ok(Decision::refused(limit));
        }
        let Some(parent) = path.parent() else {
            return Err(io::Error::other("Нужен путь к файлу или папке."));
        };
        self.weigh(path, unlock, tracked_children(parent)?.as_ref())
    }
    /// A decision with what Git tracks beside the object already known.
    fn weigh(
        &self,
        path: &Path,
        unlock: bool,
        children: Option<&HashSet<(u64, u64)>>,
    ) -> io::Result<Decision> {
        let tracked = children.is_some_and(|ids| is_tracked(ids, path));
        let inside = Inside::walk(path, 1, 5_000, &[]);
        let mut decision = self.decide(
            path,
            unlock,
            tracked,
            inside.repositories.first().map(PathBuf::as_path),
            !inside.preserved.is_empty(),
            self.sole_source(path, children.is_some()),
        )?;
        decision.repositories = inside.repositories;
        Ok(decision)
    }
    /// Decisions for many objects, as `single` makes them, with Git asked once per folder that
    /// holds some of them. The folders, then the objects, are decided side by side. An object
    /// that cannot be decided is refused with the reason.
    pub(super) fn judge(&self, paths: &[&Path], unlock: bool) -> Vec<Decision> {
        let parents = paths.iter().filter_map(|path| self.asked_in(path));
        let parents: BTreeSet<&Path> = parents.collect();
        let parents: Vec<&Path> = parents.into_iter().collect();
        let answers = each(&parents, |parent| {
            tracked_children(parent).map_err(|e| e.to_string())
        });
        let asked: BTreeMap<&Path, _> = parents.into_iter().zip(answers).collect();
        each(paths, |path| {
            let decision = match self.asked_in(path).and_then(|parent| asked.get(parent)) {
                Some(Ok(children)) => self.weigh(path, unlock, children.as_ref()),
                Some(Err(failure)) => Err(io::Error::other(failure.clone())),
                None => self.single(path, unlock),
            };
            decision.unwrap_or_else(|failure| Decision::refused(failure.to_string()))
        })
    }
    /// The folder Git is asked about for an object within the static limits.
    fn asked_in<'p>(&self, path: &'p Path) -> Option<&'p Path> {
        path.parent().filter(|_| self.bounds(path).is_none())
    }
    pub(super) fn contents(&self, dir: &Path) -> io::Result<Listing> {
        self.contents_except(dir, &[])
    }
    /// `contents` without the roots of other projects in `skipped`: they are no children of
    /// the folder, and no walk enters them.
    pub(super) fn contents_except(&self, dir: &Path, skipped: &[PathBuf]) -> io::Result<Listing> {
        if !dir.is_dir() || self.bounds_of_listing(dir).is_some() {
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
        children.retain(|child| !skipped.contains(child));
        let tracked = tracked_children(dir)?;
        let versioned = tracked.is_some();
        let tracked = tracked.unwrap_or_default();
        let inside = Inside::walk(dir, 2, 50_000, skipped);
        let nested = Inside::by_child(dir, &inside.repositories);
        let guarded = Inside::by_child(dir, &inside.preserved);
        let members: Vec<&Path> = children.iter().map(PathBuf::as_path).collect();
        let mut entries = Vec::new();
        let bounds = Bounds {
            skipped,
            until: None,
            ..Bounds::default()
        };
        let measured = disk::measure_within(&[(dir, &members)], &bounds);
        for (path, (bytes, partial)) in measured.into_iter().flatten().flatten() {
            // A child can disappear while the folder is being measured.
            let (Some(name), Ok(meta)) = (path.file_name(), fs::symlink_metadata(path)) else {
                continue;
            };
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
                decision: Decision::or_refused(self.decide(
                    path,
                    false,
                    is_tracked(&tracked, path),
                    nested.get(name).copied(),
                    guarded.contains_key(name),
                    self.sole_source(path, versioned),
                ))
                .found(nested.get(name)),
            });
        }
        entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Ok(Listing { entries, limited })
    }
    /// A folder may be listed when it is physical, inventoried and holds no Git internals.
    fn bounds_of_listing(&self, dir: &Path) -> Option<&'static str> {
        (!disk::physical(dir)
            || dir.iter().any(|part| part == ".git")
            || dir
                .ancestors()
                .take_while(|above| *above != self.home)
                .any(git_directory)
            || !self.snapshot.covers(dir))
        .then_some("outside")
    }
    #[cfg(any(target_os = "macos", test))]
    fn recycle(
        &self,
        path: &Path,
        unlock: bool,
        token: &str,
        recycler: impl FnOnce(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<Outcome> {
        self.decided(path, unlock, token)?;
        Ok(Outcome::single(path.to_path_buf(), recycler(path)?))
    }
}

/// The owner's checks for objects that another part of the engine lists on its own, with the
/// open files that part observed.
pub(crate) struct Checks<'a>(Watch<'a>);
impl<'a> Checks<'a> {
    pub(crate) fn new(
        snapshot: &'a Snapshot,
        home: &'a Path,
        activity: Activity,
    ) -> io::Result<Self> {
        Ok(Self(Watch {
            snapshot,
            home,
            activity,
            containers: Containers::observe()?,
        }))
    }
    /// Why the object stays, or `None` when it may go as it stands now. Locked data stays.
    pub(crate) fn keeps(&self, path: &Path) -> Option<String> {
        let decision = Decision::or_refused(self.0.single(path, false));
        match decision.token {
            Some(_) => None,
            None => Some(
                decision
                    .reason
                    .unwrap_or_else(|| "Объект недоступен.".into()),
            ),
        }
    }
}

/// One look at open files and containers for every object of a request.
pub(super) fn observe<'a>(snapshot: &'a Snapshot, home: &'a Path) -> io::Result<Watch<'a>> {
    // The open files and the containers are asked at once.
    let (activity, containers) = std::thread::scope(|scope| {
        let containers = scope.spawn(Containers::observe);
        (Activity::observe(), containers.join())
    });
    let activity = activity?;
    let containers = containers.map_err(|_| io::Error::other("Docker не ответил."))??;
    Ok(Watch {
        snapshot,
        home,
        activity,
        containers,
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
                decision: Decision::or_refused(watch.single(&hit.path, false)),
                hit,
            })
        })
        .collect::<io::Result<_>>()?;
    Ok(Tails { identifiers, hits })
}

/// An object outside the project folder that may leave together with the whole project.
pub(super) struct Parting {
    pub path: PathBuf,
    pub bytes: Option<u64>,
    /// The size was measured only in part: the object is at least that large.
    pub partial: bool,
    /// Present when the engine lets the object go as it stands now.
    pub token: Option<String>,
    /// Why it stays, when it does.
    pub reason: Option<String>,
}
/// Leftovers named after the project, decided as `tails` decides them, and the named
/// protected objects, decided with their lock lifted. One observation serves both lists.
///
/// A leftover leaves with the project only under an identifier of three or more dotted parts,
/// as bundle identifiers are: the project declares such a name as its own. A plain word is
/// also the name of somebody else's application (a project folder `code` and the profile of
/// an editor), so a leftover found by one stays for the owner to decide on its own.
pub(super) fn parting(
    snapshot: &Snapshot,
    project: &Path,
    home: &Path,
    unlocked: &[PathBuf],
) -> io::Result<(Vec<Parting>, Vec<Parting>)> {
    Ok(observe(snapshot, home)?.parting(project, unlocked))
}
impl Watch<'_> {
    fn parting(&self, project: &Path, unlocked: &[PathBuf]) -> (Vec<Parting>, Vec<Parting>) {
        let part = |path: &Path, (bytes, partial), unlock| {
            let decision = Decision::or_refused(self.single(path, unlock));
            Parting {
                path: path.into(),
                bytes,
                partial,
                token: decision.token,
                reason: decision.reason,
            }
        };
        let identifiers = super::tails::identifiers(project);
        let hits = super::tails::every(self.home, &identifiers);
        let outside = hits.iter().filter(|hit| !hit.path.starts_with(project));
        let leftovers = outside.map(|hit| {
            let mut leftover = part(&hit.path, (Some(hit.bytes), hit.partial), false);
            if let Some(plain) = plain_word(&hit.matched)
                && leftover.token.take().is_some()
            {
                leftover.reason = Some(plain);
            }
            leftover
        });
        let leftovers = leftovers.collect();
        let unlocked = unlocked.iter().map(|path| part(path, (None, false), true));
        (leftovers, unlocked.collect())
    }
}

/// Why a leftover found under `matched` may be somebody else's: a plain word, not an
/// identifier of three or more dotted parts that a project declares as its own.
pub(super) fn plain_word(matched: &str) -> Option<String> {
    (matched.matches('.').count() < 2).then(|| {
        format!("Совпало только имя «{matched}»: это может быть чужое. Решите о нём отдельно.")
    })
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
                decision: Decision::or_refused(watch.single(path, unlock)),
            })
        })
        .collect()
}

/// How long one look at open files and containers serves the moves of one run.
const FRESH: Duration = Duration::from_secs(5);
/// The moves of many objects in one run, on one load of the inventory by the caller. Each
/// object is decided again right before its move, its token compared, on a look at open files
/// and containers no older than `FRESH`: an object that look finds in use stays, and so does
/// one that changed. `recycle`, which other callers use for a single object, still takes a
/// fresh look of its own.
pub(super) struct Mover<'a> {
    watch: Watch<'a>,
    seen: Instant,
}
impl<'a> Mover<'a> {
    pub(super) fn new(snapshot: &'a Snapshot, home: &'a Path) -> io::Result<Self> {
        Ok(Self {
            watch: observe(snapshot, home)?,
            seen: Instant::now(),
        })
    }
    /// Decides the object again and, as its token still holds, moves it with `trash`: the
    /// Finder's Trash in a run, a test's own in a test.
    pub(super) fn recycle(
        &mut self,
        path: &Path,
        unlock: bool,
        token: &str,
        trash: &dyn Fn(&Path) -> io::Result<Outcome>,
    ) -> io::Result<Outcome> {
        if self.seen.elapsed() > FRESH {
            self.watch = observe(self.watch.snapshot, self.watch.home)?;
            self.seen = Instant::now();
        }
        self.watch.decided(path, unlock, token)?;
        trash(path)
    }
}
impl Watch<'_> {
    /// The object as it stands, still under the token the owner was given for it.
    fn decided(&self, path: &Path, unlock: bool, token: &str) -> io::Result<()> {
        let decision = self.single(path, unlock)?;
        match decision.token {
            Some(current) if current == token => Ok(()),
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
        // Open files are read once more at the last moment before the move.
        observe(&snapshot, home)?.recycle(path, unlock, token, |object| {
            if let Some(busy) = Activity::observe()?.busy(object) {
                return Err(io::Error::other(busy));
            }
            cleanup::mac_trash(object)
        })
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
                "projects": [
                    {"id": id(&project), "path": project, "links": [
                        {"finding_id": "workspace-runtime", "relation": "directory"}]},
                    // A session started in the parent folder makes that folder a row.
                    {"id": "group", "path": home.join("Work"), "links": []},
                    {"id": "inner", "path": home.join("Work/shared/inner"), "links": []},
                ],
                "findings": [
                    finding("workspace-runtime", project.join(".runtime"), "review"),
                    finding("runtime-backups", project.join(".runtime/local-backups"), "protected"),
                    finding("shared-store", home.join("Work/shared"), "review"),
                    finding("git-worktree", project.join(".worktrees/fix"), "review"),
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
        assert!(vendor.cautions.iter().any(|note| note.contains("(tool)")));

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
    fn a_choice_survives_a_refresh_that_found_the_same_and_no_other() {
        let fixture = Fixture::new();
        let cache = fixture.project.join(".runtime/cache");
        let token = |scan: &str| {
            let snapshot = Snapshot::load(&fixture.report, scan).unwrap();
            fixture
                .watch(&snapshot, &[])
                .single(&cache, false)
                .unwrap()
                .token
        };
        let first = token("scan-1");
        assert!(first.is_some());
        let rewrite = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut saved: serde_json::Value =
                serde_json::from_slice(&fs::read(&fixture.report).unwrap()).unwrap();
            change(&mut saved);
            fs::write(&fixture.report, serde_json::to_vec(&saved).unwrap()).unwrap();
        };
        // A later scan: another id, other sizes and times, the same things at the same places.
        rewrite(&|saved| {
            saved["scan_id"] = json!("scan-2");
            saved["scanned_at"] = json!(99);
            saved["findings"][0]["bytes"] = json!(123_456);
            saved["shape"] = json!("a report cannot vouch for itself");
        });
        assert!(Snapshot::load(&fixture.report, "scan-1").is_err());
        assert_eq!(token("scan-2"), first);
        // What belongs to what changed: the choice has to be made again.
        rewrite(&|saved| saved["findings"][0]["verdict"] = json!("protected"));
        assert_ne!(token("scan-2"), first);
        rewrite(&|saved| {
            saved["findings"][0]["verdict"] = json!("review");
            saved["projects"][0]["links"] = json!([]);
        });
        assert_ne!(token("scan-2"), first);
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

    #[test]
    fn git_checkouts_and_internals_stay_under_any_name() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let reason = |path: &Path| watch.single(path, true).unwrap().reason.unwrap_or_default();
        let runtime = fixture.project.join(".runtime");
        // A repository root is refused; only the folder above it carries a caution.
        assert!(reason(&runtime.join("vendor/tool")).contains("рабочая копия Git"));
        // The bare repository of a worktree layout has no `.git` in its path.
        let bare = runtime.join(".bare");
        for part in ["objects", "refs"] {
            fs::create_dir_all(bare.join(part)).unwrap();
        }
        fs::write(bare.join("HEAD"), b"ref: refs/heads/main").unwrap();
        assert!(reason(&bare).contains("Служебные данные Git"));
        assert!(reason(&bare.join("objects")).contains("Служебные данные Git"));
        assert!(watch.contents(&bare).is_err());
        // A registered checkout and every folder that holds one.
        let checkout = fixture.project.join(".worktrees/fix");
        fs::create_dir_all(&checkout).unwrap();
        assert!(reason(&checkout).contains("рабочая копия Git"));
        assert!(reason(&fixture.project.join(".worktrees")).contains("рабочая копия Git"));
    }

    #[test]
    fn a_git_failure_never_reads_as_untracked() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        fs::write(fixture.project.join(".git/HEAD"), b"broken").unwrap();
        assert!(watch.contents(&fixture.project).is_err());
        assert!(
            watch
                .single(&fixture.project.join(".runtime/cache"), false)
                .is_err()
        );
        assert!(watch.single(&fixture.project.join("src"), false).is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_tracked_folder_renamed_in_another_case_is_still_tracked() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        fs::rename(fixture.project.join("src"), fixture.project.join("SRC")).unwrap();
        let listing = watch.contents(&fixture.project).unwrap();
        let renamed = listing.entries.iter().find(|e| e.name == "SRC").unwrap();
        assert!(renamed.decision.token.is_none());
        assert!(renamed.decision.reason.as_ref().unwrap().contains("Git"));
        let single = watch.single(&fixture.project.join("SRC"), false).unwrap();
        assert!(single.token.is_none());
    }

    #[test]
    fn the_inventory_bounds_what_the_owner_can_reach() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let reason = |path: &Path| watch.single(path, true).unwrap().reason.unwrap_or_default();
        let home = &fixture.home;
        // A row that only groups projects opens nothing beside them.
        fs::create_dir_all(home.join("Work/loose")).unwrap();
        assert!(reason(&home.join("Work/loose")).contains("вне проверенной области"));
        // A catalogued folder that holds a registered project.
        fs::create_dir_all(home.join("Work/shared/inner")).unwrap();
        fs::create_dir_all(home.join("Work/shared/cache")).unwrap();
        assert!(reason(&home.join("Work/shared")).contains("находится проект"));
        assert!(
            watch
                .single(&home.join("Work/shared/cache"), false)
                .unwrap()
                .token
                .is_some()
        );
        // Home-level folders and application containers have their own limits.
        fs::create_dir_all(home.join(".pub-cache")).unwrap();
        fs::create_dir_all(home.join("Library/Containers/com.docker.docker/Data")).unwrap();
        assert!(reason(&home.join(".pub-cache")).contains("верхнего уровня"));
        let container = home.join("Library/Containers/com.docker.docker/Data");
        assert!(reason(&container).contains("macOS"));
    }

    #[test]
    fn a_leftover_leaves_with_the_project_only_under_an_identifier_it_declares() {
        let fixture = Fixture::new();
        let (home, project) = (&fixture.home, &fixture.project);
        fs::create_dir_all(project.join("src-tauri")).unwrap();
        let declared = r#"{"identifier": "dev.acme.atlas"}"#;
        fs::write(project.join("src-tauri/tauri.conf.json"), declared).unwrap();
        // The folder name `atlas` is also what somebody else's application may be called.
        let (by_name, by_identifier) = (
            home.join("Library/Application Support/Atlas"),
            home.join("Library/Caches/dev.acme.atlas"),
        );
        fs::create_dir_all(&by_name).unwrap();
        fs::create_dir_all(&by_identifier).unwrap();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let backups = project.join(".runtime/local-backups");
        let (leftovers, unlocked) = watch.parting(project, std::slice::from_ref(&backups));
        let found: Vec<&Path> = leftovers.iter().map(|l| l.path.as_path()).collect();
        assert_eq!(found, [by_name.as_path(), by_identifier.as_path()]);
        assert!(leftovers[0].token.is_none());
        let reason = leftovers[0].reason.as_deref().unwrap();
        assert!(reason.contains("Совпало только имя «atlas»"), "{reason}");
        assert!(leftovers[1].token.is_some() && leftovers[1].reason.is_none());
        // What the engine refuses anyway keeps the engine's reason.
        let busy = fixture.watch(&snapshot, &[&by_name]);
        let held = &busy.parting(project, &[]).0[0];
        assert!(
            held.reason
                .as_deref()
                .unwrap()
                .contains("работающий процесс")
        );
        // A protected object named by the caller is decided with its lock lifted.
        assert_eq!(unlocked[0].path, backups);
        assert!(unlocked[0].token.is_some());
    }

    #[test]
    fn protected_names_lock_a_folder_no_rule_has_catalogued() {
        let fixture = Fixture::new();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);
        let data = fixture.project.join(".runtime/data");
        fs::create_dir_all(data.join("old/backups")).unwrap();
        fs::write(data.join("old/backups/db.sql"), b"dump").unwrap();
        let alone = watch.single(&data, false).unwrap();
        assert!(alone.locked && alone.token.is_none());
        let listing = watch.contents(&fixture.project.join(".runtime")).unwrap();
        let listed = listing.entries.iter().find(|e| e.name == "data").unwrap();
        assert!(listed.decision.locked && listed.decision.token.is_none());
        assert!(watch.single(&data, true).unwrap().token.is_some());
    }

    #[test]
    fn the_root_of_a_project_without_git_keeps_what_no_rule_recognized() {
        let fixture = Fixture::new();
        let plain = fixture.home.join("Work/plain");
        for folder in ["src", "node_modules/pkg"] {
            fs::create_dir_all(plain.join(folder)).unwrap();
        }
        fs::write(plain.join("src/main.js"), b"run()").unwrap();
        fs::write(plain.join("package.json"), b"{}").unwrap();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&fixture.report).unwrap()).unwrap();
        saved["projects"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "plain", "path": plain, "links": []}));
        saved["findings"].as_array_mut().unwrap().push(json!({
            "id": "plain-modules", "rule": "node-modules", "path": plain.join("node_modules"),
            "action": null, "verdict": "review"}));
        fs::write(&fixture.report, serde_json::to_vec(&saved).unwrap()).unwrap();
        let snapshot = fixture.snapshot();
        let watch = fixture.watch(&snapshot, &[]);

        let listing = watch.contents(&plain).unwrap();
        let entry = |name: &str| listing.entries.iter().find(|e| e.name == name).unwrap();
        for name in ["src", "package.json"] {
            let held = &entry(name).decision;
            assert!(held.locked && held.token.is_none(), "{name} is not locked");
            assert!(
                held.cautions
                    .iter()
                    .any(|c| c.contains("единственные исходники"))
            );
        }
        let modules = &entry("node_modules").decision;
        assert!(!modules.locked && modules.token.is_some());
        // The move checks the same: locked without the owner's unlock, allowed with it.
        assert!(
            watch
                .single(&plain.join("src"), false)
                .unwrap()
                .token
                .is_none()
        );
        assert!(
            watch
                .single(&plain.join("src"), true)
                .unwrap()
                .token
                .is_some()
        );
        // Deeper parts and the root of a project under Git are not this lock's business.
        assert!(
            !watch
                .single(&plain.join("src/main.js"), false)
                .unwrap()
                .locked
        );
        let ignored = fixture.project.join("notes.txt");
        fs::write(&ignored, b"draft").unwrap();
        assert!(!watch.single(&ignored, false).unwrap().locked);
    }
}
