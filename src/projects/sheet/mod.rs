//! The plan as a document, shared by the operations that change a project on one confirmation:
//! the steps in the order they run, what stays, what stands in the way, and how each reads.
//! Each operation keeps its own acts and its own token; the vocabulary is the same.
mod text;

pub(super) use text::{shown, size};

use crate::docker::compose;
use serde::Serialize;
use serde_json::json;
use std::{
    io::{self, Write},
    path::PathBuf,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Snapshot,
    /// An export file that stands in for the snapshot.
    Export,
    Container,
    Volume,
    Image,
    Network,
    Worktree,
    Leftover,
    SessionLog,
    Folder,
    /// The engine as a whole, when it could not be asked.
    Docker,
    /// A part of the project: a folder or a file inside it, or an agent's artefact.
    Part,
    /// The Git store of the project.
    History,
}
impl From<compose::Kind> for Kind {
    fn from(kind: compose::Kind) -> Self {
        match kind {
            compose::Kind::Container => Self::Container,
            compose::Kind::Volume => Self::Volume,
            compose::Kind::Image => Self::Image,
            compose::Kind::Network => Self::Network,
        }
    }
}
/// A step names a Docker object, or a path on the disk.
pub(super) enum Place {
    Name(String),
    Path(PathBuf),
}
/// A size measured whole: nothing to say of it.
fn whole(partial: &bool) -> bool {
    !*partial
}
/// One step of a plan, as the owner reads it. What the step does when the plan is carried out
/// is the operation's own, and its plan keeps it beside the step.
#[derive(Serialize)]
pub(super) struct Step {
    pub kind: Kind,
    pub name: Option<String>,
    pub path: Option<PathBuf>,
    pub bytes: Option<u64>,
    /// The size was measured only in part: the object is at least that large.
    #[serde(skip_serializing_if = "whole")]
    pub partial: bool,
    /// What the step does, in the owner's words.
    pub effect: String,
    /// The object goes to the Finder Trash, rather than out by Git or Docker.
    pub trash: bool,
    /// The owner's confirmation of this step lifts a lock.
    pub lifts: bool,
}
impl Step {
    pub(super) fn new(kind: Kind, place: Place, bytes: Option<u64>, effect: &str) -> Self {
        let (name, path) = match place {
            Place::Name(name) => (Some(name), None),
            Place::Path(path) => (None, Some(path)),
        };
        Self {
            kind,
            name,
            path,
            bytes,
            partial: false,
            effect: effect.into(),
            trash: false,
            lifts: false,
        }
    }
    /// The step with its object going to the Finder Trash, or not.
    pub(super) fn trashing(mut self, trash: bool) -> Self {
        self.trash = trash;
        self
    }
    /// The step whose size was measured only in part, or not.
    pub(super) fn at_least(mut self, partial: bool) -> Self {
        self.partial = partial;
        self
    }
    /// The step whose confirmation lifts a lock, or not.
    pub(super) fn lifting(mut self, lifts: bool) -> Self {
        self.lifts = lifts;
        self
    }
    /// One line of progress before the step: which one of how many, and on what. The first
    /// such line of a run says that its snapshot, if it took one, is proven.
    pub(super) fn announce(&self, index: usize, of: usize, progress: &mut (dyn Write + Send)) {
        let line = json!({
            "progress": "step", "index": index, "of": of, "kind": self.kind,
            "name": self.name, "path": self.path,
        });
        let _ = writeln!(progress, "{line}");
    }
}
/// Why a run that the owner asked to stop between its steps ended where it did: after `done`
/// of the `of` steps that change something.
pub(super) fn halted(done: usize, of: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        match done {
            0 => "Остановлено по вашей команде до первого шага. Ничего не удалено.".to_owned(),
            done => format!("Остановлено по вашей команде после шага {done} из {of}."),
        },
    )
}
#[derive(Clone, Serialize)]
pub(super) struct Stay {
    pub kind: Kind,
    pub name: String,
    pub reason: String,
}
#[derive(Serialize)]
pub(super) struct Blocker {
    pub reason: String,
    /// What would lift it.
    pub lift: String,
}
impl Blocker {
    /// Every blocker ends by saying that a new plan is needed once it is lifted.
    pub(super) fn new(reason: impl Into<String>, lift: &str) -> Self {
        Self {
            reason: reason.into(),
            lift: format!("{lift}, затем запросите план заново."),
        }
    }
}
#[derive(Serialize)]
pub(super) struct Excluded {
    pub path: PathBuf,
    pub bytes: Option<u64>,
    /// The size was measured only in part: the folder is at least that large.
    #[serde(skip_serializing_if = "whole")]
    pub partial: bool,
}
#[derive(Serialize)]
pub(super) struct Archive {
    pub configured: bool,
    pub reachable: bool,
    pub repo: Option<String>,
    pub problem: Option<String>,
    /// Folders left out of the snapshot: a build or an install restores them.
    pub excluded: Vec<Excluded>,
    /// Docker volumes saved beside the folder.
    pub volumes: Vec<String>,
}
/// A step of a receipt that removed something outright, without the Trash.
#[derive(Serialize)]
pub(super) struct Removed {
    pub kind: Kind,
    pub name: Option<String>,
    pub path: Option<PathBuf>,
}
