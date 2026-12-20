//! One look at what the survey and the plan are made of: the inventory, Git, the archive, the
//! disk and one watch over open files and containers. Every row of the project is listed here,
//! however many of them the board shows.
//!
//! The parts of the look lie below it: the rows and how they are weighed (`rows`), the `local`
//! group with the search inside a folder, the linked checkouts, the Git store (`history`), the
//! word of the owner's checks on each row (`judge`), the rows found once they are asked for
//! (`reach`), the two ready choices (`presets`), and the survey made of the look with its text
//! for a model (`survey`, `brief`).

pub(super) mod brief;
mod checkouts;
pub(super) mod history;
mod judge;
pub(super) mod local;
mod presets;
pub(super) mod reach;
pub(super) mod rows;
pub(super) mod survey;

use super::Request;
use crate::{
    cleanup::metadata_stamp,
    disk::{self, Bounds},
    host::git as run,
    model::{Group, Verdict},
    owner::Watch,
    projects::{
        history::Depth,
        records, sessions,
        sheet::{Kind, Place},
    },
    scope::{self, Snapshot},
    timeline,
    vault::{self, Readiness},
    worktrees::{
        self,
        git::{self, Git as Base},
    },
};
use history::Seen;
use rows::{How, Row, Section};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    thread,
};

const DOCKER: &str = "Объект Docker показан для сведения: в этом разборе он не убирается.";

/// What a look takes in.
pub(super) struct Scope {
    /// Leftovers outside the folder.
    pub tails: bool,
    /// Sizes from the disk. Without them a row has the size the inventory measured, if any.
    pub measure: bool,
    /// How many entries a search inside one folder reads: `local::BUDGET`, or less in a test.
    pub budget: usize,
}

/// The Git state of the folder, with its first remote and the time of its last commit.
#[derive(Default, Serialize)]
pub(super) struct Git {
    #[serde(flatten)]
    pub base: Base,
    pub remote: Option<String>,
    pub last_commit_at: Option<u64>,
}
impl Git {
    fn observe(root: &Path) -> Self {
        let base = git::observe(root);
        let text = |args: &[&str]| {
            let answer = run(root, args).and_then(|reply| reply.output()).ok()?;
            String::from_utf8(answer).ok()
        };
        let asked = base.repository;
        let remotes = asked.then(|| text(&["remote"])).flatten();
        let last = asked
            .then(|| text(&["log", "-1", "--format=%ct", "HEAD"]))
            .flatten();
        Self {
            base,
            remote: remotes.and_then(|names| Some(names.lines().next()?.to_owned())),
            last_commit_at: last.and_then(|time| time.trim().parse().ok()),
        }
    }
}

pub(super) struct Look<'a> {
    pub request: &'a Request<'a>,
    pub snapshot: &'a Snapshot,
    pub watch: Watch<'a>,
    /// The project's id in the inventory.
    pub project: String,
    pub root: PathBuf,
    /// The metadata stamp of the root folder itself.
    pub stamp: String,
    pub bytes: Option<u64>,
    pub git: Git,
    pub archive: Readiness,
    /// New work in the folder, relative to the root, when Git answered.
    pub untracked: Option<Vec<String>>,
    /// Settings and keys in the folder, relative to the root, when they were listed.
    pub settings: Option<Vec<String>>,
    /// Settings and keys found inside the rows that were decided.
    pub found: Vec<String>,
    pub rows: Vec<Row>,
    /// The project's own session logs with their sizes, as a record would be given them.
    pub logs: Vec<(PathBuf, u64)>,
    /// Every linked checkout of the folder's repository, as Git lists them now.
    pub checkouts: Vec<PathBuf>,
    /// The Git store of a repository of its own, until the survey takes it.
    pub store: Option<Seen>,
    /// The roots of the other projects of the inventory: a store one of them takes objects
    /// from is not cut.
    pub others: Vec<PathBuf>,
    /// The roots of the other projects of the inventory inside the folder. They have boards of
    /// their own: nothing in them is walked, listed or counted here.
    pub nested: Vec<PathBuf>,
    /// Leftovers outside the folder were looked for.
    pub tails: bool,
    /// How many entries a search inside one folder reads.
    pub budget: usize,
    /// Sizes still being measured on the disk, beside the rest of the look.
    measuring: Vec<thread::JoinHandle<Sizes>>,
}
/// Sizes from the disk by path. A size that is not complete is `None`.
pub(super) type Sizes = HashMap<PathBuf, Option<u64>>;

/// A thread of a look that broke down leaves the look unanswered.
fn broken<T>(_: T) -> io::Error {
    io::Error::other("Проверка проекта прервалась. Повторите её.")
}
fn joined<T>(handle: thread::ScopedJoinHandle<'_, T>) -> io::Result<T> {
    handle.join().map_err(broken)
}
/// Measures these groups of paths on a thread of their own, each group in one walk that does
/// not enter `skipped`.
fn measure(
    groups: Vec<(PathBuf, Vec<PathBuf>)>,
    skipped: Vec<PathBuf>,
) -> thread::JoinHandle<Sizes> {
    thread::spawn(move || sizes(groups, &skipped))
}
/// A path as the owner reads it: from the root inside the project, from the home folder
/// outside it.
pub(super) fn shown(root: &Path, home: &Path, path: &Path) -> String {
    match (path.strip_prefix(root), path.strip_prefix(home)) {
        (Ok(inside), _) if path != root => inside.display().to_string(),
        (_, Ok(home)) => format!("~/{}", home.display()),
        _ => path.display().to_string(),
    }
}
/// Sizes from the disk for these groups of paths, each group in one walk, the groups side by
/// side.
fn sizes(groups: Vec<(PathBuf, Vec<PathBuf>)>, skipped: &[PathBuf]) -> Sizes {
    let members = groups
        .iter()
        .map(|(_, members)| members.iter().map(PathBuf::as_path));
    let members: Vec<Vec<&Path>> = members.map(Iterator::collect).collect();
    let jobs = groups.iter().zip(&members);
    let jobs: Vec<(&Path, &[&Path])> = jobs
        .map(|((outer, _), m)| (outer.as_path(), &m[..]))
        .collect();
    let bounds = Bounds {
        skipped,
        until: None,
        ..Bounds::default()
    };
    let measured = disk::measure_within(&jobs, &bounds)
        .into_iter()
        .flatten()
        .flatten();
    let sized =
        measured.map(|(path, (bytes, partial))| (path.to_path_buf(), (!partial).then_some(bytes)));
    sized.collect()
}

/// The findings linked to the project, each in its group, and the project's own session logs
/// with their sizes.
fn findings(
    snapshot: &Snapshot,
    project: &scope::Project,
    root: &Path,
    home: &Path,
) -> (Vec<Row>, Vec<(PathBuf, u64)>) {
    let logs = sessions::of(snapshot, project);
    let mut rows = Vec::new();
    // A finding can be linked twice: as a folder and as a session log.
    let mut linked: BTreeMap<&str, (&scope::Row, bool)> = BTreeMap::new();
    for (row, relation) in snapshot.linked(project) {
        let entry = linked.entry(row.id.as_str()).or_insert((row, false));
        entry.1 |= relation == "session_log";
    }
    for (finding, log) in linked.into_values() {
        let Some(section) = section(finding, log, root) else {
            continue;
        };
        let title = finding
            .title
            .clone()
            .unwrap_or_else(|| finding.rule.clone());
        let place = match &finding.path {
            Some(path) => Place::Path(path.clone()),
            None => Place::Name(title.clone()),
        };
        // A folder of logs Claude Code named alike for another working folder too.
        let folder = (log && section == Section::Agents).then_some(finding.path.as_deref());
        let held = |folder: &Path| logs.held.iter().find(|(path, _)| path == folder);
        let mixed = folder.flatten().and_then(held).map(|(_, mixed)| mixed);
        let how = if section == Section::Docker {
            How::Held(DOCKER.into())
        } else if snapshot.shared(finding) && log {
            How::Held("Журнал связан и с другим проектом.".into())
        } else if snapshot.shared(finding) {
            How::Held("Объект связан и с другим проектом: решите о нём отдельно.".into())
        } else if let Some(mixed) = mixed {
            How::Held(mixed.said(home))
        } else {
            How::Owner { lock: None }
        };
        let mut row = Row::new(section, title, &finding.rule, place, how);
        row.finding = Some(finding.id.clone());
        row.bytes = finding.bytes.filter(|_| !finding.partial);
        row.rebuilt = (matches!(finding.group, Some(Group::Build | Group::Packages))
            && finding.verdict != Verdict::Protected)
            || finding.verdict == Verdict::Rebuildable;
        if log
            && section == Section::Agents
            && !finding.path.as_ref().is_some_and(|p| p.starts_with(root))
        {
            row.step = Kind::SessionLog;
        }
        rows.push(row);
    }
    (rows, logs.own)
}

/// The group of a finding linked to the project, if the board shows it.
fn section(row: &scope::Row, log: bool, root: &Path) -> Option<Section> {
    if row.rule.starts_with("docker-") {
        return Some(Section::Docker);
    }
    let path = row.path.as_deref()?;
    let inside = path != root && path.starts_with(root);
    Some(match (row.group?, inside) {
        (Group::Build | Group::Packages, true) => Section::Rebuild,
        (Group::Worktrees, _) => Section::Worktrees,
        (Group::Agents, true) => Section::Agents,
        (Group::Agents, false) if log => Section::Agents,
        (Group::Workspace, true) if row.verdict == Verdict::Protected => Section::Backups,
        (Group::Workspace, true) => Section::Local,
        _ => return None,
    })
}

impl<'a> Look<'a> {
    /// One look at the project. `sight` looks at open files and containers; it runs while Git
    /// is asked about the folder, and the folder is measured, when `scope` asks for sizes, from
    /// the moment its rows are known.
    pub(super) fn observe(
        request: &'a Request<'a>,
        snapshot: &'a Snapshot,
        sight: impl FnOnce() -> io::Result<Watch<'a>> + Send,
        scope: Scope,
    ) -> io::Result<Self> {
        let project = snapshot.project(request.project)?;
        if !snapshot.placed(project, request.home) {
            return Err(io::Error::other("Корень вне доступной области."));
        }
        let root = project.path.clone();
        if !root.is_dir() {
            return Err(io::Error::other("Корень проекта не папка."));
        }
        // A folder that holds other projects is theirs to list, and what lies in them is theirs.
        let nested = snapshot.nested(project);
        // A root the inventory does not offer holds a project all the same, but has no board:
        // what was found in it shows on this one, and is measured here.
        let holds = snapshot.holds_projects(project);
        let theirs = |path: &Path| nested.iter().any(|root| path.starts_with(root));
        let own = git::own(&root);
        let others = snapshot.others(project);
        let (watch, git, (rows, logs), entries, measuring, store) = thread::scope(|threads| {
            let watch = threads.spawn(sight);
            // The quick look at the Git store asks neither the server nor the archive.
            let store = threads.spawn(|| {
                let config = request.config;
                own.then(|| history::seen(&root, config, Depth::Quick, &others))
                    .flatten()
            });
            let listing = threads.spawn(|| (!holds).then(|| local::listing(&root)).flatten());
            // Where the checkouts are, to measure them; what they hold is asked later.
            let checkouts = threads.spawn(|| {
                let paths = own.then(|| worktrees::paths(&root).ok());
                paths.flatten().unwrap_or_default()
            });
            let git = Git::observe(&root);
            let (mut rows, logs) = findings(snapshot, project, &root, request.home);
            rows.retain(|row| !row.path.as_deref().is_some_and(theirs));
            let listing = joined(listing)?;
            let local = (!holds).then(|| {
                let repository = git.base.repository;
                local::entries(snapshot, &root, request.home, repository, listing)
            });
            let mut entries = local.flatten();
            if let Some(entries) = &mut entries {
                rows.append(&mut entries.rows);
            }
            // The folder in one walk with every row and checkout inside it, a checkout outside it
            // in a walk of its own.
            let (inner, outer): (Vec<_>, Vec<_>) = joined(checkouts)?
                .into_iter()
                .filter(|path| !theirs(path))
                .partition(|path| path.starts_with(&root));
            let inside = rows.iter().filter(|row| row.section != Section::Docker);
            let inside = inside.filter_map(|row| row.path.clone().filter(|p| p.starts_with(&root)));
            let members = [vec![root.clone()], inside.collect(), inner].concat();
            let mut groups = vec![(root.clone(), members)];
            groups.extend(outer.into_iter().map(|path| (path.clone(), vec![path])));
            let measuring = scope.measure.then(|| measure(groups, nested.clone()));
            let watch = joined(watch)??;
            let store = joined(store)?;
            io::Result::Ok((watch, git, (rows, logs), entries, measuring, store))
        })?;
        let (untracked, settings) = entries.map_or((None, None), |e| (e.untracked, e.settings));
        let mut look = Self {
            request,
            snapshot,
            watch,
            project: project.id.clone(),
            stamp: metadata_stamp(&root)?,
            bytes: None,
            git,
            // Only a plan with a snapshot opens the archive.
            archive: vault::glance(request.config),
            untracked,
            settings,
            found: vec![],
            rows,
            logs,
            checkouts: vec![],
            store: None,
            others,
            nested,
            tails: false,
            budget: scope.budget,
            measuring: measuring.into_iter().collect(),
            root,
        };
        let sorted = own.then(|| {
            let roots = snapshot.roots();
            worktrees::sorted(&look.root, roots, look.watch.activity())
        });
        look.checkouts(sorted)?;
        look.history(store);
        // A checkout as Git lists it comes before a finding of the same place, so that the
        // finding is the row that gives way.
        look.rows
            .sort_by_key(|row| (row.section, row.kind != "worktree"));
        if scope.tails {
            look.leftovers();
        }
        look.settle();
        Ok(look)
    }
    /// The folder's name.
    pub(super) fn name(&self) -> String {
        let name = self.root.file_name().map(|name| name.to_string_lossy());
        name.map_or_else(|| self.root.display().to_string(), |n| n.into_owned())
    }
    /// A path as the owner reads it.
    pub(super) fn shown(&self, path: &Path) -> String {
        shown(&self.root, self.request.home, path)
    }

    /// Drops a second row of the same place, holds what the archive or the app's folder lies
    /// in, and links every row to the nearest row whose folder holds it. The rows of the Git
    /// store share its folder and hold no other row.
    pub(super) fn settle(&mut self) {
        let mut seen = HashSet::new();
        let place = |row: &Row| match (row.section, &row.path) {
            (Section::History, _) | (_, None) => Err(row.id.clone()),
            (_, Some(path)) => Ok(path.clone()),
        };
        self.rows.retain(|row| seen.insert(place(row)));
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let request = self.request;
        let mut own = vec![real(request.config), real(request.report)];
        own.extend(
            self.archive
                .repo
                .as_deref()
                .map(|repo| real(Path::new(repo))),
        );
        // QtClean's folder for records and exports is the owner's data, wherever it lies.
        own.push(real(&records::folder(request.config, request.home)));
        let folders: HashMap<PathBuf, String> = self
            .rows
            .iter()
            .filter(|row| row.section != Section::History)
            .filter_map(|row| Some((row.path.clone()?, row.id.clone())))
            .collect();
        for row in &mut self.rows {
            let Some(path) = row.path.as_deref() else {
                continue;
            };
            if own.iter().any(|kept| kept.starts_with(path)) {
                row.how = How::Held("Здесь лежит архив или папка QtClean.".into());
            }
            let mut above = path.ancestors().skip(1);
            let parent = above.find_map(|folder| folders.get(folder)).cloned();
            row.parent = parent.filter(|_| row.section != Section::History);
            row.changed_at = row.changed_at.or_else(|| timeline::changed(path));
        }
    }
    /// Waits for the sizes measured beside the look and gives them to the folder and to its
    /// rows.
    pub(super) fn sized(&mut self) -> io::Result<()> {
        for measuring in std::mem::take(&mut self.measuring) {
            let sizes = measuring.join().map_err(broken)?;
            if let Some(bytes) = sizes.get(&self.root) {
                self.bytes = *bytes;
            }
            for row in &mut self.rows {
                if let Some(bytes) = row.path.as_ref().and_then(|path| sizes.get(path)) {
                    row.bytes = *bytes;
                }
            }
        }
        Ok(())
    }
    /// The folder's size without the rows inside it that no other row holds. The Git store
    /// stays whatever is chosen, so it is part of the rest.
    pub(super) fn rest(&self) -> Option<u64> {
        let rows = self.rows.iter().filter(|row| row.parent.is_none());
        let rows = rows.filter(|row| row.section != Section::History);
        let inside =
            rows.filter(|row| row.path.as_ref().is_some_and(|p| p.starts_with(&self.root)));
        let taken = inside
            .map(|row| row.bytes)
            .try_fold(0u64, |sum, bytes| Some(sum + bytes?));
        Some(self.bytes?.saturating_sub(taken?))
    }
}
