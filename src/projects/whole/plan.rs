//! The plan as a document: the steps the removal will take, what stays, what stands in the
//! way, and the token that stands for the owner's word on exactly this plan.
use super::git::Git;
use crate::{
    docker::compose::{self, Member},
    model::{Ticket, digest},
    vault::Readiness,
};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Snapshot,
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
/// What a step does when the plan is carried out.
pub(super) enum Act {
    Snapshot,
    Docker(Member),
    Worktree(Ticket),
    /// A move to the Trash through the owner's checks, with the token they gave for it.
    Trash {
        unlock: bool,
        token: String,
    },
    Folder,
}
impl Act {
    /// What ties the step to one exact object in one exact state.
    fn proof(&self) -> &str {
        match self {
            Self::Snapshot | Self::Folder => "",
            Self::Docker(member) => &member.id,
            Self::Worktree(ticket) => &ticket.token,
            Self::Trash { token, .. } => token,
        }
    }
}
/// A step names a Docker object, or a path on the disk.
pub(super) enum Place {
    Name(String),
    Path(PathBuf),
}
#[derive(Serialize)]
pub(super) struct Step {
    pub kind: Kind,
    pub name: Option<String>,
    pub path: Option<PathBuf>,
    pub bytes: Option<u64>,
    /// What the step does, in the owner's words.
    pub effect: String,
    #[serde(skip)]
    pub act: Act,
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
#[derive(Serialize)]
pub(super) struct Excluded {
    pub path: PathBuf,
    pub bytes: Option<u64>,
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

#[derive(Serialize)]
pub struct Plan {
    pub(super) project: String,
    pub(super) root: PathBuf,
    pub(super) bytes: Option<u64>,
    pub(super) git: Git,
    pub(super) archive: Archive,
    /// In the order they run.
    pub(super) steps: Vec<Step>,
    pub(super) stays: Vec<Stay>,
    pub(super) blockers: Vec<Blocker>,
    /// The owner's confirmation of exactly this plan. Absent while something blocks it.
    pub(super) token: Option<String>,
}

impl Plan {
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
    /// Every blocker ends by saying that a new plan is needed once it is lifted.
    pub(super) fn block(&mut self, reason: impl Into<String>, lift: &str) {
        self.blockers.push(Blocker {
            reason: reason.into(),
            lift: format!("{lift}, затем запросите план заново."),
        });
    }
    pub(super) fn stay(&mut self, kind: Kind, name: impl Into<String>, reason: impl Into<String>) {
        self.stays.push(Stay {
            kind,
            name: name.into(),
            reason: reason.into(),
        });
    }
    pub(super) fn step(
        &mut self,
        kind: Kind,
        place: Place,
        bytes: Option<u64>,
        effect: &str,
        act: Act,
    ) {
        let (name, path) = match place {
            Place::Name(name) => (Some(name), None),
            Place::Path(path) => (None, Some(path)),
        };
        self.steps.push(Step {
            kind,
            name,
            path,
            bytes,
            effect: effect.into(),
            act,
        });
    }
    /// Everything the confirmation is given for: the inventory, the project, the state of the
    /// folder and of Git, the archive, and every object with the proof of its own state.
    pub(super) fn seal(
        &self,
        scan: &str,
        project: &str,
        stamp: &str,
        archive: &Readiness,
    ) -> String {
        let steps = self.steps.iter();
        let steps = steps.map(|step| (step.kind, &step.name, &step.path, step.act.proof()));
        let steps: Vec<_> = steps.collect();
        let stays: Vec<_> = self.stays.iter().map(|s| (s.kind, &s.name)).collect();
        let excluded: Vec<_> = self.archive.excluded.iter().map(|e| &e.path).collect();
        let git = (&self.git.refs, &self.git.tree);
        let archive = (&archive.repo, &archive.id);
        let facts = (
            "whole-v1", scan, project, &self.root, stamp, git, archive, excluded, steps, stays,
        );
        digest(&serde_json::to_vec(&facts).expect("serializable facts"))
    }
}
