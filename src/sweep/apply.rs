//! Taking the rows the owner chose: the sweep is made again, and only its own free rows, named
//! by id, are touched, each after the last decision at that moment.
use super::{
    Group, Row,
    docker::{self, Cache, Probe},
    look::Look,
    moment::Moment,
    places::{Kind, Places, Way},
    remove::{self, Fate, Tally},
};
use crate::{catalog::Catalog, cleanup::Transfer, disk, host::Activity, scope::Snapshot};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

/// The rows the owner took, by id.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Take {
    pub take: Vec<String>,
}

#[derive(Serialize, Default)]
pub struct Receipt {
    deleted: Vec<Deleted>,
    moved: Vec<Transfer>,
    emptied: Option<Emptied>,
    kept: Vec<Kept>,
    /// The size of what was deleted and emptied. What went to the Trash is not free yet.
    freed: u64,
    /// How much the free space of the home's volume grew over the run, which is less than
    /// `freed` when removed files had other names or clones elsewhere. Absent when the volume
    /// cannot tell.
    gained: Option<u64>,
}
#[derive(Serialize)]
struct Deleted {
    id: String,
    /// None for an object without a place on disk, such as Docker's build cache.
    path: Option<PathBuf>,
    bytes: u64,
}
#[derive(Serialize)]
struct Emptied {
    count: u64,
    bytes: u64,
}
#[derive(Serialize, Debug)]
pub(super) struct Kept {
    id: String,
    /// Absent when the id names no row of the sweep.
    path: Option<PathBuf>,
    reason: String,
}

/// What `run` asks of the system, so that a test can play it.
pub(super) struct Hooks<'h> {
    /// A look at open files.
    pub(super) look: &'h mut dyn FnMut() -> Result<Activity, String>,
    /// Moves an object to the Trash and tells where it went.
    pub(super) recycle: &'h mut dyn FnMut(&Path) -> io::Result<Option<PathBuf>>,
    /// How old a look at open files may be when the next object is decided.
    pub(super) fresh: Duration,
    /// How Docker is asked about its build cache and told to prune it.
    pub(super) docker: Probe,
}

/// Sweeps again and takes the rows named by `take` that are free in this new sweep. A `quiet`
/// run sweeps as a quiet look does: what macOS would ask about is neither read nor taken.
pub fn apply(
    report: &Path,
    scan: &str,
    home: &Path,
    quiet: bool,
    take: &[String],
) -> io::Result<Receipt> {
    let mut look = super::observe;
    let mut recycle = recycle;
    let hooks = Hooks {
        look: &mut look,
        recycle: &mut recycle,
        fresh: Duration::from_secs(5),
        docker: Probe::default(),
    };
    run(report, scan, home, quiet, take, hooks)
}
#[cfg(target_os = "macos")]
fn recycle(path: &Path) -> io::Result<Option<PathBuf>> {
    crate::cleanup::mac_trash(path)
}
#[cfg(not(target_os = "macos"))]
fn recycle(_: &Path) -> io::Result<Option<PathBuf>> {
    Err(io::Error::other(
        "Системная Корзина пока доступна на macOS.",
    ))
}

pub(super) fn run(
    report: &Path,
    scan: &str,
    home: &Path,
    quiet: bool,
    take: &[String],
    hooks: Hooks,
) -> io::Result<Receipt> {
    let free = || disk::volume(home).map(|(_, free)| free);
    let before = free();
    let snapshot = Snapshot::load(report, scan)?;
    // Only the catalog built into the engine says what a finding is.
    let catalog = Catalog::load(None)?;
    let silent = quiet && !super::places::full_access(home);
    let places = Places::new(home, silent);
    let look = Look::new(home, &snapshot, &places, &catalog, (hooks.look)(), silent)
        .with_docker(hooks.docker.clone());
    let groups = look.board(&mut |_| {});
    let (mut chosen, mut kept) = pick(&groups, take);
    // Docker stopped answering since the look: its row is kept with Docker's own sentence.
    if let Some(Cache::Denied(said, Some(context))) = look.cache() {
        let id = docker::row_id(context);
        for one in kept.iter_mut().filter(|one| one.id == id) {
            one.reason = (*said).into();
        }
    }
    // The Trash is emptied before anything of the owner's is moved into it.
    chosen.sort_by_key(|(kind, _)| *kind != Kind::Trash);
    let mut receipt = Receipt {
        kept,
        ..Receipt::default()
    };
    let mut moment = Moment::new(home, &places, &snapshot, &catalog, hooks.look, hooks.fresh);
    for (kind, row) in chosen {
        if kind == Kind::Docker {
            receipt.prune(row, &hooks.docker, look.cache());
            continue;
        }
        match row.admitted(kind, &mut moment) {
            Ok(()) => receipt.take(kind, row, &mut *hooks.recycle),
            Err(reason) => receipt.keep(row, reason),
        }
    }
    Ok(receipt.grown(before, free()))
}

/// Why the Trash's row of an earlier look takes nothing.
pub(super) const TRASH_CHANGED: &str = "Корзина изменилась после проверки. Проверьте ещё раз.";

/// The rows of a fresh sweep that the ids name, in the order given and each once. An id this
/// sweep does not have, and a row that is held, are kept with the reason.
///
/// Only an id can choose a row, and every row comes from the sweep's own places. A path given
/// in place of an id is just one more id the sweep does not have, so no object is ever chosen
/// by a path from outside. The Trash's row of a look that saw other entries in it is no row of
/// this sweep: the Trash is kept whole, with the reason.
pub(super) fn pick<'a>(groups: &'a [Group], take: &[String]) -> (Vec<(Kind, &'a Row)>, Vec<Kept>) {
    let mut chosen = Vec::new();
    let mut kept = Vec::new();
    let mut once = HashSet::new();
    for id in take.iter().filter(|id| once.insert(id.as_str())) {
        let found = groups.iter().find_map(|group| group.row(id));
        let changed = groups.iter().find_map(|group| group.trash_was(id));
        match (found, changed) {
            (Some((kind, row)), _) => match row.stays() {
                None => chosen.push((kind, row)),
                Some(reason) => kept.push(Kept {
                    id: id.clone(),
                    path: row.place(),
                    reason,
                }),
            },
            (None, Some(trash)) => kept.push(Kept {
                id: id.clone(),
                path: trash.place(),
                reason: TRASH_CHANGED.into(),
            }),
            (None, None) => kept.push(Kept {
                id: id.clone(),
                path: None,
                reason: "Этой строки больше нет в списке. Обновите его.".into(),
            }),
        }
    }
    (chosen, kept)
}

/// The reason an object kept part of itself. It always names something: the entry that
/// stayed, or the object itself when that is what could not be read.
pub(super) fn left(object: &Path, stayed: u64, first: &Path, error: &io::Error) -> String {
    let inside = first.strip_prefix(object).unwrap_or(first);
    let named = if inside.as_os_str().is_empty() {
        object.file_name().map_or(object, Path::new)
    } else {
        inside
    };
    format!(
        "Не удалось удалить {stayed} шт., например «{}»: {error}.",
        named.display()
    )
}

/// What an object still takes after a removal.
fn left_bytes(path: &Path) -> u64 {
    let measured = disk::measure_group(path, &[path]);
    measured.first().map_or(0, |(_, (bytes, _))| *bytes)
}

impl Receipt {
    /// The receipt with how much the free space of the home's volume grew between `before` and
    /// `after`, when the volume told both.
    fn grown(mut self, before: Option<u64>, after: Option<u64>) -> Self {
        self.gained = before
            .zip(after)
            .map(|(before, after)| after.saturating_sub(before));
        self
    }
    fn keep(&mut self, row: &Row, reason: String) {
        self.kept.push(row.kept(reason));
    }
    /// Prunes the build cache of the builder the look measured.
    fn prune(&mut self, row: &Row, probe: &Probe, cache: Option<&Cache>) {
        let Some(Cache::Measured { context, .. }) = cache else {
            return self.keep(row, docker::STOPPED.into());
        };
        match docker::prune(&probe.tool, context) {
            Ok(bytes) => {
                self.deleted.push(row.deleted(bytes));
                self.freed += bytes;
            }
            Err(reason) => self.keep(row, reason),
        }
    }
    fn take(
        &mut self,
        kind: Kind,
        row: &Row,
        recycle: &mut dyn FnMut(&Path) -> io::Result<Option<PathBuf>>,
    ) {
        match kind.way() {
            Way::Trash => match row.recycle(recycle) {
                Ok(moved) => self.moved.push(moved),
                Err(error) => self.keep(row, format!("Не удалось переместить в Корзину: {error}.")),
            },
            Way::Delete => match row.delete() {
                Ok((freed, stayed)) => {
                    if let Some(bytes) = freed {
                        self.deleted.push(row.deleted(bytes));
                        self.freed += bytes;
                    }
                    if let Some(reason) = stayed {
                        self.keep(row, reason);
                    }
                }
                Err(error) => self.keep(row, format!("Не удалось удалить: {error}.")),
            },
            Way::Empty => match row.empty() {
                Ok((emptied, stayed)) => {
                    self.freed += emptied.bytes;
                    self.emptied = Some(emptied);
                    if let Some(reason) = stayed {
                        self.keep(row, reason);
                    }
                }
                Err(error) => self.keep(row, format!("Не удалось очистить Корзину: {error}.")),
            },
        }
    }
}

/// Taking a row: it is decided again at that moment, and its object goes the way of its group.
impl Row {
    /// Whether the row may still be taken, decided again right before it is touched.
    fn admitted(&self, kind: Kind, moment: &mut Moment) -> Result<(), String> {
        moment.admit(kind, &self.path)
    }
    /// The receipt's line for a row that stays, and why.
    fn kept(&self, reason: String) -> Kept {
        Kept {
            id: self.id.clone(),
            path: self.place(),
            reason,
        }
    }
    /// The receipt's line for what of the row was deleted.
    fn deleted(&self, bytes: u64) -> Deleted {
        Deleted {
            id: self.id.clone(),
            path: self.place(),
            bytes,
        }
    }
    /// Moves the row's object to the Trash: where it went.
    fn recycle(
        &self,
        recycle: &mut dyn FnMut(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<Transfer> {
        recycle(&self.path).map(|trash| Transfer::new(self.path.clone(), trash))
    }
    /// Deletes the row's object for good. What that freed, when anything went, is measured
    /// again, so that the receipt agrees with the sweep's sizes; and why part of it stayed.
    fn delete(&self) -> io::Result<(Option<u64>, Option<String>)> {
        let tally = remove::delete(&self.path)?;
        let freed = (tally.removed > 0)
            .then(|| (self.bytes.unwrap_or_default()).saturating_sub(left_bytes(&self.path)));
        Ok((freed, self.stayed(&tally)))
    }
    /// Empties the Trash of the entries the look saw in it: what went, and why some stayed.
    fn empty(&self) -> io::Result<(Emptied, Option<String>)> {
        let (fates, tally) = remove::empty(&self.path, &self.seen)?;
        let mut emptied = Emptied { count: 0, bytes: 0 };
        for (entry, fate) in self.seen.iter().zip(fates) {
            let bytes = match fate {
                Fate::Removed => entry.bytes,
                Fate::Stayed => entry
                    .bytes
                    .saturating_sub(left_bytes(&self.path.join(&entry.name))),
                Fate::Gone => continue,
            };
            emptied.count += u64::from(fate == Fate::Removed);
            emptied.bytes += bytes;
        }
        Ok((emptied, self.stayed(&tally)))
    }
    /// Why part of the object stayed after a removal, if any did.
    fn stayed(&self, tally: &Tally) -> Option<String> {
        let (first, error) = tally.first.as_ref()?;
        Some(left(&self.path, tally.stayed, first, error))
    }
}
