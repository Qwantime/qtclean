//! The sweep: the ordinary junk of a Mac in the home folder, by group, taken on one press.
//! Caches and logs are deleted at once; the owner's own files go to the Finder Trash with a
//! receipt; the Trash is emptied only when its row is taken.
//!
//! This is the one part of the engine that deletes for good, so it can only ever reach what its
//! own code lists: a short list of places in `places`, all found from the home folder, and the
//! inventory's findings that the catalog built into the engine would have made itself. What
//! the inventory protects, or names as its own, is left to it. The caller names rows by id and
//! never by path. Each object is decided again right before it is touched, and no link is ever
//! followed.
mod apply;
mod docker;
mod inside;
mod look;
mod moment;
mod names;
mod places;
mod remove;
mod row;
#[cfg(test)]
mod tests;

pub use apply::{Receipt, Take, apply};
pub use row::Row;

use crate::{catalog::Catalog, host::Activity, scope::Snapshot};
use places::{Kind, Places, Way};
use serde::Serialize;
use std::{
    collections::HashSet,
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// A group shows this many of its largest rows and counts the rest in `more`.
const SHOWN: usize = 300;

#[derive(Serialize)]
pub struct Sweep {
    groups: Vec<Group>,
}
#[derive(Serialize)]
pub struct Group {
    id: Kind,
    way: Way,
    /// Looked at, or left alone by a quiet sweep: then nothing of it is known.
    state: Reach,
    /// Every row of the group that was looked at, the ones left out included.
    bytes: Option<u64>,
    /// Why one of the group's places could not be read. A denied place is never shown as empty.
    denied: Option<String>,
    /// What closed that place. Only `privacy` is opened by Full Disk Access.
    cause: Option<Cause>,
    more: Option<More>,
    rows: Vec<Row>,
}
/// Whether the sweep looked at a group or a place.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum Reach {
    Looked,
    /// A quiet sweep without Full Disk Access did not read it: macOS would have asked.
    Unasked,
}
/// Why a place could not be read.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum Cause {
    /// macOS refused it: Full Disk Access opens it.
    Privacy,
    /// The place is a link, or leads elsewhere.
    Link,
    /// A file lies where the folder should be.
    File,
    /// The place is on another volume.
    Volume,
    /// Any other error.
    Other,
}
/// A place that could not be read: what to tell the owner, and why.
#[derive(Clone, Debug)]
pub(super) struct Denial {
    said: String,
    cause: Cause,
}
impl Denial {
    pub(super) fn new(cause: Cause, said: impl Into<String>) -> Self {
        Self {
            said: said.into(),
            cause,
        }
    }
    pub(super) fn said(&self) -> &str {
        &self.said
    }
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct More {
    count: usize,
    bytes: u64,
}
impl Group {
    fn new(kind: Kind, mut rows: Vec<Row>, denied: Option<Denial>) -> Self {
        rows.sort_by(Row::order);
        Self {
            id: kind,
            way: kind.way(),
            state: Reach::Looked,
            bytes: Some(Row::total(&rows)),
            cause: denied.as_ref().map(|denial| denial.cause),
            denied: denied.map(|denial| denial.said),
            more: None,
            rows,
        }
    }
    /// A group a quiet sweep did not read at all.
    fn unasked(kind: Kind) -> Self {
        Self {
            state: Reach::Unasked,
            bytes: None,
            ..Self::new(kind, vec![], None)
        }
    }
    /// The largest rows, and what was left out.
    fn shown(mut self) -> Self {
        if self.rows.len() > SHOWN {
            let rest = self.rows.split_off(SHOWN);
            self.more = Some(More {
                count: rest.len(),
                bytes: Row::total(&rest),
            });
        }
        self
    }
    /// Adds the places of this group's rows to those a later group may not take.
    fn claim(&self, claimed: &mut HashSet<PathBuf>) {
        claimed.extend(self.rows.iter().filter_map(Row::place));
    }
    /// The row of this group that `id` names, with the group's kind.
    fn row(&self, id: &str) -> Option<(Kind, &Row)> {
        let row = self.rows.iter().find(|row| row.named(id))?;
        Some((self.id, row))
    }
    /// The Trash's row of this look, when `id` names the Trash as an earlier look saw it.
    fn trash_was(&self, id: &str) -> Option<&Row> {
        if self.id != Kind::Trash {
            return None;
        }
        self.rows.iter().find(|row| row.was(id))
    }
}

/// What a file or folder is, whatever path leads to it.
fn identity(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}
fn observe() -> Result<Activity, String> {
    Activity::observe().map_err(|e| format!("Не удалось проверить, чем заняты файлы: {e}."))
}

/// Every group with its rows. Changes nothing. A line `{"group": …, "bytes": …}` goes to
/// `progress` as each group is complete. A `quiet` sweep reads no place macOS would ask the
/// owner about, unless the engine has Full Disk Access.
pub fn sweep(
    report: &Path,
    scan: &str,
    home: &Path,
    quiet: bool,
    progress: &mut dyn Write,
) -> io::Result<Sweep> {
    let snapshot = Snapshot::load(report, scan)?;
    // Only the catalog built into the engine says what a finding is.
    let catalog = Catalog::load(None)?;
    let silent = quiet && !places::full_access(home);
    let places = Places::new(home, silent);
    let look = look::Look::new(home, &snapshot, &places, &catalog, observe(), silent);
    #[derive(Serialize)]
    struct Done {
        group: Kind,
        bytes: Option<u64>,
    }
    let groups = look.board(&mut |group| {
        let done = Done {
            group: group.id,
            bytes: group.bytes,
        };
        if serde_json::to_writer(&mut *progress, &done).is_ok() {
            let _ = writeln!(progress);
        }
    });
    Ok(Sweep {
        groups: groups.into_iter().map(Group::shown).collect(),
    })
}
