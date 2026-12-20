//! The plan as a document: the steps the removal will take, what stays, what stands in the
//! way, and the token that stands for the owner's word on exactly this plan.
use super::keep::{ExportFile, Keep};
use crate::{
    docker::compose::Member,
    model::Limit,
    model::{Ticket, digest},
    projects::{libraries::Mention, sheet},
    vault::Readiness,
    worktrees::git::Git,
};
use serde::Serialize;
use std::path::PathBuf;

pub(super) use sheet::{Archive, Blocker, Excluded, Kind, Place, Stay, Step};

/// What a step does when the plan is carried out.
pub(super) enum Act {
    Snapshot,
    /// The export file is read whole and must have the SHA-256 its note records, this one.
    Export {
        sha256: String,
    },
    Docker(Member),
    Worktree(Ticket),
    /// A linked checkout goes to the Trash as a folder, with what it holds. `proof` is the
    /// state it was seen in.
    Checkout {
        proof: String,
    },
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
            Self::Export { sha256 } => sha256,
            Self::Docker(member) => &member.id,
            Self::Worktree(ticket) => &ticket.token,
            Self::Checkout { proof } => proof,
            Self::Trash { token, .. } => token,
        }
    }
}
#[derive(Serialize)]
pub struct Plan {
    pub(super) project: String,
    pub(super) root: PathBuf,
    pub(super) bytes: Option<u64>,
    pub(super) git: Git,
    pub(super) archive: Archive,
    /// What stands in for the project once it is gone: `archive`, `none` or `export`.
    pub(super) keep: Keep,
    /// The export that stands in for the snapshot, as far as it could be read.
    pub(super) export: Option<ExportFile>,
    /// In the order they run.
    pub(super) steps: Vec<Step>,
    /// What each step does when the plan is carried out, in the order of `steps`.
    #[serde(skip)]
    pub(super) acts: Vec<Act>,
    pub(super) stays: Vec<Stay>,
    pub(super) blockers: Vec<Blocker>,
    /// What the owner should know before confirming that stands in the way of nothing.
    pub(super) cautions: Vec<String>,
    /// How far other projects' manifests were searched for this one.
    pub(super) checked: Checked,
    /// Where the list of those manifests falls short.
    #[serde(skip)]
    pub(super) limits: Vec<Limit>,
    /// The owner's confirmation of exactly this plan. Absent while something blocks it.
    pub(super) token: Option<String>,
}

/// How far other projects' manifests were searched: how many, how many could not be read,
/// and whether the inventory's list of them falls short.
#[derive(Serialize)]
pub(super) struct Checked {
    pub(super) manifests: usize,
    pub(super) unread: usize,
    pub(super) partial: bool,
}

impl Plan {
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
    /// Every blocker ends by saying that a new plan is needed once it is lifted.
    pub(super) fn block(&mut self, reason: impl Into<String>, lift: &str) {
        self.blockers.push(Blocker::new(reason, lift));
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
        let trash = matches!(act, Act::Trash { .. } | Act::Folder | Act::Checkout { .. });
        let lifts = matches!(act, Act::Trash { unlock: true, .. });
        let step = Step::new(kind, place, bytes, effect);
        self.steps.push(step.trashing(trash).lifting(lifts));
        self.acts.push(act);
    }
    /// The last step's size was measured only in part, or not.
    pub(super) fn at_least(&mut self, partial: bool) {
        if let Some(step) = self.steps.pop() {
            self.steps.push(step.at_least(partial));
        }
    }
    /// Everything the confirmation is given for: the inventory, the project, the state of the
    /// folder and of Git, what stands in for the project, every object with the proof of its
    /// own state, what other projects' manifests mention of it, which of them could not be
    /// read, and how far they were searched. The archive is part of it only when the snapshot
    /// goes there, and the export by its file and the SHA-256 its note records.
    pub(super) fn seal(
        &self,
        scan: &str,
        project: &str,
        stamp: &str,
        archive: &Readiness,
        seen: (&[&(PathBuf, Mention)], &[&PathBuf]),
    ) -> String {
        let steps = self.steps.iter();
        let steps = steps.zip(&self.acts);
        let steps = steps.map(|(step, act)| (step.kind, &step.name, &step.path, act.proof()));
        let steps: Vec<_> = steps.collect();
        let stays: Vec<_> = self.stays.iter().map(|s| (s.kind, &s.name)).collect();
        let excluded: Vec<_> = self.archive.excluded.iter().map(|e| &e.path).collect();
        let git = (&self.git.refs, &self.git.tree);
        let archive = (self.keep == Keep::Archive).then_some((&archive.repo, &archive.id));
        let export = self
            .export
            .as_ref()
            .map(|export| (&export.file, &export.sha256));
        let keep = (&self.keep, export, archive);
        // How many manifests were searched is shown, not confirmed: a branch switched in another
        // repository during a snapshot changes it and nothing the owner was told.
        let checked = self.checked.partial;
        let facts = (
            "whole-v4", scan, project, &self.root, stamp, git, keep, excluded, steps, stays, seen,
            checked,
        );
        digest(&serde_json::to_vec(&facts).expect("serializable facts"))
    }
}
