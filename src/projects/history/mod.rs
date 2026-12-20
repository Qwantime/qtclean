//! The Git store of a project: what it holds, packing it without losing anything, cutting the
//! local history down to the tips of the refs, and bringing that history back.
//!
//! The history is cut only when it exists somewhere else: on the server, as the last fetch or
//! push left the remote-tracking refs and as the server itself still lists them, or in the
//! archive, saved there first as one bundle. A note in the Git directory says where it went.
//! The boundary is drawn at exactly the tips found kept there; whatever is written meanwhile
//! stays. Every step that could lose something is checked before Git is let to drop objects,
//! and a failure before the drop takes the cut back.

mod back;
mod cut;
mod git;
mod guard;
mod held;
mod share;
mod store;

use crate::projects::scope::Snapshot;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// In the Git directory: the note of a cut, and the folder that holds the bundle meanwhile.
const NOTE: &str = "qtclean-history.json";
const FOLDER: &str = "qtclean-history";
const BUNDLE: &str = "history.bundle";

/// How far a look goes. A quick one reads the repository and the archive's settings and asks
/// nobody else: no server, no restic, no list of open files. A full one asks them all, as the
/// cut itself does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Depth {
    Quick,
    Full,
}

/// One look at the store. An answer Git did not give is `None`, never zero or `false`.
#[derive(Serialize)]
pub struct Store {
    /// Allocated size of the Git directory that all checkouts share.
    pub bytes: Option<u64>,
    /// Loose objects, packs and the bytes of garbage, as `git count-objects -v` counts them.
    pub loose: Option<u64>,
    pub packs: Option<u64>,
    pub garbage_bytes: Option<u64>,
    /// Commits reachable from all refs and from the HEAD of every checkout.
    pub commits: Option<u64>,
    /// Distinct commits that the refs, tags peeled, and the checkouts' HEADs point to.
    pub tips: Option<usize>,
    pub shallow: Option<bool>,
    /// The remote the current branch tracks, else the first remote.
    pub remote: Option<String>,
    /// Every commit a branch or a tag reaches is reachable from a remote-tracking ref.
    pub pushed: Option<bool>,
    pub stashes: Option<usize>,
    /// Why nothing may be done now and what lifts it, in one sentence.
    pub held: Option<String>,
    /// The note an earlier cut left.
    pub cut: Option<Note>,
    pub can_shallow: Prospect,
}
/// Where the cut history stays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Remote,
    Bundle,
}
/// Whether the history may be cut, said before the owner asks for it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(untagged)]
pub enum Prospect {
    Allowed { way: Way, note: String },
    Refused { refused: String, lift: String },
}
/// `qtclean-history.json` in the Git directory: what a cut did and where the history went.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    /// Seconds since 1970.
    pub time: u64,
    pub way: Way,
    pub remote: Option<String>,
    /// Where that remote was, for when its name is gone.
    pub url: Option<String>,
    /// The archive's repository and restic's id of it.
    pub archive: Option<String>,
    pub archive_id: Option<String>,
    pub snapshots: Vec<String>,
    /// Commits reachable from all refs before the cut.
    pub commits: u64,
    /// The commits the boundary was drawn at, as `shallow` lists them.
    pub tips: Vec<String>,
}
impl Note {
    fn read(common: &Path) -> io::Result<Option<Self>> {
        let raw = match fs::read(common.join(NOTE)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        serde_json::from_slice(&raw).map(Some).map_err(|e| {
            io::Error::other(format!("Записка {NOTE} об обрезке истории повреждена: {e}"))
        })
    }
    /// Replaces the file in one step, so a reader never sees half of it.
    fn write(&self, common: &Path) -> io::Result<()> {
        let draft = common.join(format!("{NOTE}.{}", std::process::id()));
        fs::write(&draft, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&draft, common.join(NOTE)).inspect_err(|_| {
            let _ = fs::remove_file(&draft);
        })
    }
    fn remove(common: &Path) -> io::Result<()> {
        fs::remove_file(common.join(NOTE))
    }
}
/// Bytes of the Git directory before and after.
#[derive(Debug, Serialize)]
pub struct Packed {
    pub before: Option<u64>,
    pub after: Option<u64>,
}
#[derive(Debug, Serialize)]
pub struct Cut {
    pub way: Way,
    pub before: Option<u64>,
    pub after: Option<u64>,
    pub commits_before: u64,
    /// The archive's snapshot of the bundle, when the history went there.
    pub snapshots: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct Restored {
    /// Commits reachable from all refs once the history is back.
    pub commits: u64,
}

/// One look at the store. `None`: the folder is not a repository of its own (no repository, a
/// folder inside a larger one, or a linked checkout). `config` is the app's folder with the
/// archive's settings: whether the history could go there is part of the answer. `others` are
/// the roots of the other projects of the inventory, as for `shallow`.
pub fn look(
    root: &Path,
    config: &Path,
    depth: Depth,
    others: &[PathBuf],
) -> io::Result<Option<Store>> {
    match git::Repo::open(root)? {
        Some(repo) => store::look(&repo, config, depth, others).map(Some),
        None => Ok(None),
    }
}

/// Packs the store. Every commit a branch, a tag or the stash reaches stays; what an amend or a
/// reset dropped more than a week ago goes.
pub fn compact(root: &Path) -> io::Result<Packed> {
    cut::compact(root)
}

/// Cuts the local history down to the tips of the refs, once it is kept on the server or in
/// the archive. The tips do not change: the checkouts, the index and the working trees stay as
/// they were. `others` are the roots of the other projects of the inventory: a store that one
/// of them takes objects from is not cut. `way` is where the owner was told the history
/// stays: when the cut would keep it elsewhere now, it refuses. Progress goes to `progress`,
/// one JSON object per line.
pub fn shallow(
    root: &Path,
    config: &Path,
    others: &[PathBuf],
    way: Way,
    progress: &mut (dyn Write + Send),
) -> io::Result<Cut> {
    cut::shallow(root, config, others, way, progress, &mut |_| {})
}

/// Moments of a cut, at which a test acts as the owner would meanwhile.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moment {
    /// The way is decided; on the server's way the server has confirmed the tips.
    Checked,
    /// The bundle is written and holds the tips; the archive has not saved it yet.
    Bundled,
    /// The boundary is drawn and not yet checked.
    Drawn,
}
/// `shallow` with a test's hand in it. Not for the app.
#[doc(hidden)]
pub fn shallow_with(
    root: &Path,
    config: &Path,
    others: &[PathBuf],
    way: Way,
    progress: &mut (dyn Write + Send),
    meanwhile: &mut dyn FnMut(Moment),
) -> io::Result<Cut> {
    cut::shallow(root, config, others, way, progress, meanwhile)
}

/// Brings back the history that `shallow` cut, from where its note says it went.
pub fn restore(
    root: &Path,
    config: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<Restored> {
    back::restore(root, config, progress)
}

/// The root of a project of the inventory, checked the way the whole-project removal checks it.
pub fn root(report: &Path, scan: &str, project: &str, home: &Path) -> io::Result<PathBuf> {
    let snapshot = Snapshot::load(report, scan)?;
    let found = snapshot.project(project)?;
    snapshot.check_structure(found, home)?;
    if !found.path.is_dir() {
        return Err(io::Error::other("Корень проекта не папка."));
    }
    Ok(found.path.clone())
}

/// One line of progress for a Git step, in the shape of the archive's own lines.
fn say(progress: &mut (dyn Write + Send), item: &str) {
    let step = json!({
        "progress": "git", "item": item, "percent": null, "bytes_done": 0,
        "total_bytes": null, "files_done": 0, "total_files": null,
    });
    let _ = writeln!(progress, "{step}");
}
