//! One row of the board: an object the sweep may take, its id, and why it stays when it does.
use super::{places::Kind, remove::Seen};
use crate::model::{digest, hex};
use serde::Serialize;
use std::{
    cmp::Ordering,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Row {
    pub(super) id: String,
    pub(super) name: String,
    /// None for an object that has no place on disk, such as Docker's build cache.
    #[serde(serialize_with = "placed")]
    pub(super) path: PathBuf,
    /// Unknown for a place a quiet sweep did not read.
    pub(super) bytes: Option<u64>,
    pub(super) changed_at: Option<u64>,
    pub(super) state: State,
    pub(super) reason: Option<String>,
    /// Part of the default selection.
    pub(super) smart: bool,
    /// The bundle identifier of the application the row belongs to, when the sweep knows it.
    pub(super) bundle: Option<String>,
    /// For the Trash, the entries the look saw in it: only these are emptied.
    #[serde(skip)]
    pub(super) seen: Vec<Seen>,
}
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Free,
    Held,
    /// A place a quiet sweep did not read. It is never taken.
    Unasked,
}

/// Why a row of a place that was not read stays.
const UNASKED: &str = "Без полного доступа к диску QtClean сюда не заглядывал: macOS спросила бы.";

impl Row {
    pub(super) fn new(
        kind: Kind,
        name: String,
        path: PathBuf,
        bytes: u64,
        held: Option<String>,
    ) -> Self {
        Self {
            id: row_id(kind, &path),
            smart: held.is_none() && kind.smart(&name),
            changed_at: crate::timeline::changed(&path),
            state: if held.is_some() {
                State::Held
            } else {
                State::Free
            },
            reason: held,
            name,
            path,
            bytes: Some(bytes),
            bundle: None,
            seen: vec![],
        }
    }
    /// A place a quiet sweep did not read: nothing of it is known, not even its date.
    pub(super) fn unasked(kind: Kind, name: String, path: PathBuf) -> Self {
        Self {
            id: row_id(kind, &path),
            smart: false,
            changed_at: None,
            state: State::Unasked,
            reason: Some(UNASKED.into()),
            name,
            path,
            bytes: None,
            bundle: None,
            seen: vec![],
        }
    }
    /// Docker's build cache: what a prune would give back, never part of the default.
    pub(super) fn docker(id: String, name: String, bytes: u64) -> Self {
        Self {
            id,
            name,
            path: PathBuf::new(),
            bytes: Some(bytes),
            changed_at: None,
            state: State::Free,
            reason: None,
            smart: false,
            bundle: None,
            seen: vec![],
        }
    }
    /// The row with the entries the look saw inside its object. For the Trash these are what is
    /// emptied, and they make the row's id: a Trash that changed since is another row.
    pub(super) fn holding(mut self, kind: Kind, seen: Vec<Seen>) -> Self {
        if kind == Kind::Trash {
            self.id = trash_id(&self.path, &seen);
        }
        self.seen = seen;
        self
    }
    /// The row with the bundle identifier of the application it belongs to.
    pub(super) fn of_bundle(mut self, bundle: Option<String>) -> Self {
        self.bundle = bundle;
        self
    }
    /// Where the row lies on disk, if anywhere.
    pub(super) fn place(&self) -> Option<PathBuf> {
        (!self.path.as_os_str().is_empty()).then(|| self.path.clone())
    }
    /// Whether `id` names this row.
    pub(super) fn named(&self, id: &str) -> bool {
        self.id == id
    }
    /// Whether `id` names the Trash of this row as an earlier look saw it: the same path, with
    /// other entries in it.
    pub(super) fn was(&self, id: &str) -> bool {
        fn base(id: &str) -> Option<&str> {
            id.split_once('-').map(|(base, _)| base)
        }
        base(&self.id).is_some_and(|ours| base(id) == Some(ours))
    }
    /// Why the row may not be taken, or nothing when it is free.
    pub(super) fn stays(&self) -> Option<String> {
        (self.state != State::Free).then(|| self.reason.clone().unwrap_or_default())
    }
    /// Larger rows first, then by name: the order of the rows of a group.
    pub(super) fn order(a: &Self, b: &Self) -> Ordering {
        b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name))
    }
    /// What the rows take together, of what is known.
    pub(super) fn total(rows: &[Self]) -> u64 {
        rows.iter().filter_map(|row| row.bytes).sum()
    }
}
/// A path, or nothing for a row that has none.
fn placed<S: serde::Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
    if path.as_os_str().is_empty() {
        to.serialize_none()
    } else {
        to.serialize_some(path)
    }
}
/// A row is the same row while it is the same path in the same group.
pub(super) fn row_id(kind: Kind, path: &Path) -> String {
    let seed = serde_json::json!(["sweep-row-v1", kind.id(), path.to_string_lossy()]);
    digest(seed.to_string().as_bytes())
}
/// The Trash's row is the same row only while the Trash holds what the look saw: the id of its
/// path, and a digest of its entries by name, device, node, change time and size, in the order
/// of their names. A Trash that changed since, also inside a folder that lies in it, is another
/// row, and its old id takes nothing.
fn trash_id(path: &Path, seen: &[Seen]) -> String {
    let mut entries: Vec<String> = seen
        .iter()
        .map(|entry| {
            let (at, nanos) = entry.changed;
            let name = hex(entry.name.as_bytes());
            format!(
                "{name}:{}:{}:{at}.{nanos}:{}",
                entry.device, entry.node, entry.bytes
            )
        })
        .collect();
    entries.sort();
    let entries = digest(entries.join("\n").as_bytes());
    format!("{}-{entries}", row_id(Kind::Trash, path))
}
