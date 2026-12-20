//! The plan for the rows the owner ticked: the steps in the order they run, what stays, what
//! stands in the way, and the token that stands for the owner's word on exactly this plan.
//!
//! What becomes of each chosen row is decided in `outcome`, the snapshot a plan may begin with
//! in `snapshot`, and the plan as the owner reads it in `text`.

mod outcome;
mod snapshot;
mod text;

use super::{
    Choice, Request,
    look::{Git, Look, Scope, local},
};
use crate::{
    model::{Ticket, digest},
    owner::{self, Watch},
    projects::{
        history::Way,
        sheet::{self, Archive, Blocker, Kind, Stay},
    },
    scope::Snapshot,
    vault,
};
use outcome::Outcome;
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashMap},
    io,
    path::PathBuf,
};

/// What the `history` module does to the Git store: packs it, or cuts its history the way
/// the owner was told it stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Store {
    Compact,
    Shallow(Way),
}
/// Why a pack that was ticked is not a step of its own.
pub(super) const PACKED: &str =
    "Обрезка истории сама упаковывает хранилище: отдельная упаковка не нужна.";
/// A plan with more steps than one call of `trash` may name is put to the owner in person.
const AT_ONCE: usize = 30;

/// What a step does when the plan is carried out.
pub(super) enum Act {
    Snapshot,
    /// `git worktree remove` of a clean checkout that the primary one has merged.
    Remove(Ticket),
    /// A checkout with unsaved work to the Trash, then out of Git's records.
    Discard(Ticket),
    /// The Git store, by the `history` module, with the note of where its history stays.
    Store(Store, String),
    /// A move to the Trash through the owner's checks, with the token they gave for it.
    Trash {
        unlock: bool,
        token: String,
    },
}
impl Act {
    /// What ties the step to one exact object in one exact state.
    fn proof(&self) -> &str {
        match self {
            Self::Snapshot => "",
            Self::Store(_, way) => way,
            Self::Remove(ticket) | Self::Discard(ticket) => &ticket.token,
            Self::Trash { token, .. } => token,
        }
    }
}
pub(super) use sheet::Step;

#[derive(Serialize)]
pub struct Plan {
    pub(super) project: String,
    pub(super) root: PathBuf,
    pub(super) bytes: Option<u64>,
    pub(super) git: Git,
    pub(super) archive: Archive,
    /// In the order they run.
    pub(super) steps: Vec<Step>,
    /// What each step does when the plan is carried out, in the order of `steps`.
    #[serde(skip)]
    pub(super) acts: Vec<Act>,
    pub(super) stays: Vec<Stay>,
    pub(super) blockers: Vec<Blocker>,
    /// What leaves the disk or goes to the Trash. Unknown when the size of one step is.
    pub(super) frees: Option<u64>,
    /// What the owner's checks said about the objects of the steps, each once.
    pub(super) cautions: Vec<String>,
    /// The owner's confirmation of exactly this plan. Absent while something blocks it, and
    /// when there is nothing to cut.
    pub(super) token: Option<String>,
    /// For each step, whether its confirmation lifts a lock.
    #[serde(skip)]
    pub(super) lifted: Vec<bool>,
    /// Only the owner in person may confirm this plan.
    #[serde(skip)]
    pub(super) in_person: bool,
    /// The pack that was ticked beside the cut of the history. It runs when the cut does not.
    #[serde(skip)]
    pub(super) fallback: Option<Step>,
    /// The roots of the other projects of the inventory, for the cut of the history.
    #[serde(skip)]
    pub(super) others: Vec<PathBuf>,
}

impl Plan {
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
    /// For each step in the order they run, whether its confirmation lifts a lock: of
    /// protected data, of a checkout with work of its own, of the history.
    pub fn lifted(&self) -> &[bool] {
        &self.lifted
    }
    /// Only the owner in person may confirm this plan, whatever the access: it unlocks rows,
    /// takes a snapshot, cuts the history, or has more steps than one move to the Trash may
    /// name. Each of these is sealed in the token, so the plan carried out says the same.
    pub fn in_person(&self) -> bool {
        self.in_person
    }
    /// What cutting the chosen rows would do as things stand now, with the owner's own look at
    /// open files and containers.
    pub(super) fn of(request: &Request, choice: &Choice) -> io::Result<Self> {
        let snapshot = Snapshot::load(request.report, request.scan)?;
        let sight = || owner::observe(&snapshot, request.home);
        Self::look(request, &snapshot, sight, choice)
    }
    pub(super) fn look<'a>(
        request: &'a Request<'a>,
        snapshot: &'a Snapshot,
        sight: impl FnOnce() -> io::Result<Watch<'a>> + Send,
        choice: &Choice,
    ) -> io::Result<Self> {
        let scope = Scope {
            tails: false,
            measure: true,
            budget: local::BUDGET,
        };
        let mut look = Look::observe(request, snapshot, sight, scope)?;
        // Only a snapshot needs the archive opened.
        if choice.snapshot {
            look.open_archive();
        }
        // The rows are named by their whole ids from here on: a short id the agent read in the
        // brief names exactly one row, or the plan is refused.
        let choice = &Choice {
            inside: look.open(&choice.inside)?,
            cut: look.whole(&choice.cut)?,
            unlock: look.whole(&choice.unlock)?,
            snapshot: choice.snapshot,
        };
        // Only a plan that cuts the history asks the server or the archive whether it may.
        if look.cuts_history(&choice.cut) {
            look.deepen();
            look.whole(&choice.cut)?;
        }
        look.sized()?;
        let chosen = look.at(&choice.cut);
        Ok(Self::compose(look, choice, chosen))
    }

    fn compose(mut look: Look, choice: &Choice, chosen: BTreeSet<usize>) -> Self {
        let outcomes = look.fates(choice, chosen);
        let mut plan = Self {
            project: look.name(),
            root: look.root.clone(),
            bytes: look.bytes,
            git: Git::default(),
            archive: look.plan_archive(),
            steps: vec![],
            acts: vec![],
            stays: vec![],
            blockers: vec![],
            frees: None,
            cautions: vec![],
            token: None,
            lifted: vec![],
            in_person: false,
            fallback: None,
            others: look.others.clone(),
        };
        if choice.snapshot {
            plan.snapshot(look.restorable());
        }
        // A snapshot lifts no lock: the owner is asked in person for it anyway.
        plan.lifted.resize(plan.steps.len(), false);
        // Git's own removals first, then the checkouts that go to the Trash, the moves of
        // paths, and the Git store last: the cut of the history, then the pack.
        let mut phases: [Vec<(Step, Act, Vec<String>)>; 4] = Default::default();
        for outcome in outcomes {
            match outcome {
                Outcome::Step {
                    phase,
                    step,
                    act,
                    cautions,
                } => phases[phase].push((step, act, cautions)),
                Outcome::Stay(stay) => plan.stays.push(stay),
            }
        }
        let store = &mut phases[3];
        let shallow = |act: &Act| matches!(act, Act::Store(Store::Shallow(_), _));
        store.sort_by_key(|(_, act, _)| !shallow(act));
        // The cut packs the store as well. Should it not happen, the pack runs after all.
        let cuts = store.iter().any(|(_, act, _)| shallow(act));
        if cuts {
            let packs = |act: &Act| matches!(act, Act::Store(Store::Compact, _));
            let (packed, cut): (Vec<_>, Vec<_>) =
                store.drain(..).partition(|(_, act, _)| packs(act));
            *store = cut;
            if let Some((step, _, _)) = packed.into_iter().next() {
                let name = step.path.as_ref().map(|path| path.display().to_string());
                plan.stays.push(Stay {
                    kind: step.kind,
                    name: name.or(step.name.clone()).unwrap_or_default(),
                    reason: PACKED.into(),
                });
                plan.fallback = Some(step);
            }
        }
        for (step, act, cautions) in phases.into_iter().flatten() {
            for caution in cautions {
                if !plan.cautions.contains(&caution) {
                    plan.cautions.push(caution);
                }
            }
            plan.lifted.push(step.lifts);
            plan.steps.push(step);
            plan.acts.push(act);
        }
        plan.in_person =
            !choice.unlock.is_empty() || choice.snapshot || cuts || plan.steps.len() > AT_ONCE;
        // What packing or cutting the history frees is known only once it is done: the
        // receipt counts it.
        let cut = plan.steps.iter().filter(|step| step.kind != Kind::Snapshot);
        plan.frees = cut
            .clone()
            .filter(|step| step.kind != Kind::History)
            .map(|step| step.bytes)
            .try_fold(0u64, |sum, bytes| Some(sum + bytes?));
        if plan.blockers.is_empty() && cut.count() > 0 {
            plan.token = Some(plan.seal(&look, choice));
        }
        plan.git = look.git;
        plan
    }

    pub(super) fn block(&mut self, reason: impl Into<String>, lift: &str) {
        self.blockers.push(Blocker::new(reason, lift));
    }

    /// Everything the confirmation is given for: the inventory, the project, the state of the
    /// folder and of Git, the archive when a snapshot is asked for, the choice, and every
    /// object with the proof of its own state.
    fn seal(&self, look: &Look, choice: &Choice) -> String {
        // Whether a step lifts a lock is sealed with it: a lock that appears meanwhile is
        // another plan.
        let steps = self.steps.iter().zip(&self.acts).zip(&self.lifted);
        let steps = steps
            .map(|((step, act), lifted)| (step.kind, &step.name, &step.path, act.proof(), lifted));
        let steps: Vec<_> = steps.collect();
        let stays: Vec<_> = self.stays.iter().map(|s| (s.kind, &s.name)).collect();
        let excluded: Vec<_> = self.archive.excluded.iter().map(|e| &e.path).collect();
        let sorted = |ids: &[String]| {
            let mut ids: Vec<String> = ids.to_vec();
            ids.sort();
            ids.dedup();
            ids
        };
        let (shape, project, stamp, git, archive) = look.sealed(choice.snapshot);
        let chosen = (
            sorted(&choice.cut),
            sorted(&choice.unlock),
            choice.snapshot,
            &choice.inside,
        );
        let facts = (
            "trim-v1", shape, project, &self.root, stamp, git, archive, excluded, chosen, steps,
            stays,
        );
        digest(&serde_json::to_vec(&facts).expect("serializable facts"))
    }
}

/// A repository, and the same repository by restic's own id.
type Repository<'a> = (&'a Option<String>, &'a Option<String>);
/// What a plan's token holds of the look: the inventory, the project, the metadata stamp of its
/// folder, the state of Git, and the archive when the plan takes a snapshot.
type Sealed<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Repository<'a>,
    Option<Repository<'a>>,
);

impl Look<'_> {
    /// Opens the archive, when it is set up, so that a snapshot can be planned.
    fn open_archive(&mut self) {
        if self.archive.configured {
            self.archive = vault::readiness(self.request.config);
        }
    }
    /// The archive as a plan shows it, before a snapshot names what it leaves out.
    fn plan_archive(&self) -> Archive {
        Archive {
            configured: self.archive.configured,
            reachable: self.archive.reachable,
            repo: self.archive.repo.clone(),
            problem: self.archive.problem.clone(),
            excluded: vec![],
            volumes: vec![],
        }
    }
    /// Where the rows these whole ids name lie in the look.
    fn at(&self, ids: &[String]) -> BTreeSet<usize> {
        let at: HashMap<&str, usize> = (self.rows.iter().enumerate())
            .map(|(at, row)| (row.id.as_str(), at))
            .collect();
        ids.iter()
            .filter_map(|id| at.get(id.as_str()).copied())
            .collect()
    }
    fn sealed(&self, snapshot: bool) -> Sealed<'_> {
        let git = (&self.git.base.refs, &self.git.base.tree);
        let archive = snapshot.then_some((&self.archive.repo, &self.archive.id));
        let (shape, project, stamp) = (&self.snapshot.shape, &self.project, &self.stamp);
        (shape, project, stamp, git, archive)
    }
}
