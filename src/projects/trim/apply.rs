//! Carrying out a confirmed plan. A snapshot, when asked for, is taken and proven before the
//! first step, and the project is looked at once more after it. Then each step cuts one row in
//! the plan's order, and the first failure stops the run with what was done so far. The moves
//! of one run share one load of the inventory and, for a few seconds at a time, one look at
//! open files; each object is still decided again right before it moves.
use super::{
    Choice, Request,
    plan::{Act, PACKED, Plan, Step, Store},
};
use crate::{
    cleanup::{Outcome, Transfer},
    owner::Mover,
    projects::{
        history::{self, Cut, Depth, Packed, Way},
        sheet::{Removed, Stay, halted},
    },
    scope::Snapshot,
    vault::{self, Backup, BackupReport, Verified, process::Between},
    worktrees,
};
use serde::Serialize;

/// Why a pack that was left to the cut stays undone when the cut stopped after its boundary.
pub(super) const UNPACKED: &str = "Сжатие не выполнено: обрезка истории остановилась раньше.";
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

/// How the snapshots are marked in the archive.
const LABEL: &str = "перед разбором проекта";

/// What was done, in the order it was done.
#[derive(Serialize)]
pub struct Receipt {
    project: String,
    root: PathBuf,
    /// The repository the snapshot is in.
    archive: Option<String>,
    /// The full id of the snapshot taken, if one was asked for.
    snapshots: Vec<String>,
    backup: Option<BackupReport>,
    /// restic listed the snapshot, walked it and read all of its data back.
    verified: Vec<Verified>,
    /// Checkouts Git removed.
    removed: Vec<Removed>,
    /// Moves to the Trash, each with the place the Finder gave the object.
    moved: Vec<Transfer>,
    /// What was done to the Git store.
    history: History,
    kept: Vec<Stay>,
    /// What the steps that were done took on the disk. Unknown when the size of one is.
    freed: Option<u64>,
    /// Why the run did not finish.
    stopped: Option<String>,
    /// Every chosen step was done: the run did not stop, and no step of the Git store stayed.
    done: bool,
    /// A chosen step of the Git store was not done.
    #[serde(skip)]
    missed: bool,
}

/// The Git store before and after a pack, and a cut with where its history went.
#[derive(Default, Serialize)]
struct History {
    compact: Option<Packed>,
    shallow: Option<Shallow>,
}
/// A cut of the history. `checked`: Git found the store whole after it. When it did not, the
/// boundary stays drawn and the history is where the note says; the sizes are what is known.
#[derive(Serialize)]
struct Shallow {
    #[serde(flatten)]
    cut: Cut,
    checked: bool,
}

/// What a run does with its own hands. A test gives its own.
pub(super) struct Hands<'a> {
    /// Takes a path to the Trash.
    pub trash: &'a dyn Fn(&Path) -> io::Result<Outcome>,
    /// Cuts the project's history, keeping it the way the owner was told.
    pub cut: &'a dyn Fn(Way, &mut (dyn Write + Send)) -> io::Result<Cut>,
    /// The owner asked the run to stop: it ends before the next step.
    pub stop: &'a dyn Fn() -> bool,
}

/// What a step of the store freed counts as soon as it is known.
fn freed(before: Option<u64>, after: Option<u64>, receipt: &mut Receipt) {
    let less = before.zip(after).map(|(b, a)| b.saturating_sub(a));
    receipt.freed = receipt.freed.zip(less).map(|(sum, less)| sum + less);
}
/// A chosen step that was not done, with the reason the engine gave.
fn stay(step: &Step, failure: io::Error) -> Stay {
    let name = step.path.as_ref().map(|path| path.display().to_string());
    Stay {
        kind: step.kind,
        name: name.or(step.name.clone()).unwrap_or_default(),
        reason: failure.to_string(),
    }
}

#[cfg(target_os = "macos")]
fn trash(path: &Path) -> io::Result<Outcome> {
    let target = crate::cleanup::mac_trash(path)?;
    Ok(Outcome::single(path.into(), target))
}
#[cfg(not(target_os = "macos"))]
fn trash(_: &Path) -> io::Result<Outcome> {
    Err(no_trash())
}
fn no_trash() -> io::Error {
    io::Error::other("Системная Корзина пока доступна на macOS.")
}

impl Plan {
    /// The token is the owner's word on exactly this plan.
    pub(super) fn confirm(&self, token: &str) -> io::Result<()> {
        if let Some(blocker) = self.blockers.first() {
            return Err(io::Error::other(format!(
                "{} {}",
                blocker.reason, blocker.lift
            )));
        }
        let Some(agreed) = &self.token else {
            return Err(io::Error::other(
                "В плане нечего убирать. Отметьте строки и запросите план заново.",
            ));
        };
        if agreed != token {
            return Err(io::Error::other(
                "Проект изменился после показа плана. Запросите план заново.",
            ));
        }
        // Without a Trash nothing that needs one may start.
        let moves = |act: &Act| matches!(act, Act::Discard(_) | Act::Trash { .. });
        if !cfg!(target_os = "macos") && self.acts.iter().any(moves) {
            return Err(no_trash());
        }
        Ok(())
    }

    pub(super) fn carry_out(
        &self,
        request: &Request,
        choice: &Choice,
        progress: &mut (dyn Write + Send),
    ) -> Receipt {
        let cut = |way, progress: &mut (dyn Write + Send)| {
            history::shallow(&self.root, request.config, &self.others, way, progress)
        };
        // From here on a request to stop ends the run between two steps, not in one.
        let between = Between::start();
        let stop = || between.asked();
        let hands = Hands {
            trash: &trash,
            cut: &cut,
            stop: &stop,
        };
        self.carry_out_with(request, choice, progress, &hands)
    }
    /// `carry_out` with these hands.
    pub(super) fn carry_out_with(
        &self,
        request: &Request,
        choice: &Choice,
        progress: &mut (dyn Write + Send),
        hands: &Hands,
    ) -> Receipt {
        let mut receipt = Receipt {
            project: self.project.clone(),
            root: self.root.clone(),
            archive: self.archive.repo.clone().filter(|_| choice.snapshot),
            snapshots: vec![],
            backup: None,
            verified: vec![],
            removed: vec![],
            moved: vec![],
            history: History::default(),
            kept: self.stays.clone(),
            freed: Some(0),
            stopped: None,
            done: false,
            missed: false,
        };
        let done = self.run(request, choice, progress, hands, &mut receipt);
        receipt.stopped = done.err().map(|failure| failure.to_string());
        receipt.done = receipt.stopped.is_none() && !receipt.missed;
        receipt
    }
    fn run(
        &self,
        request: &Request,
        choice: &Choice,
        progress: &mut (dyn Write + Send),
        hands: &Hands,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        if choice.snapshot {
            self.secure(request, choice, progress, receipt)?;
        }
        let moves = self.acts.iter().any(|act| matches!(act, Act::Trash { .. }));
        let snapshot = moves.then(|| Snapshot::load(request.report, request.scan));
        let snapshot = snapshot.transpose()?;
        let mover = snapshot.as_ref().map(|s| Mover::new(s, request.home));
        let mut mover = mover.transpose()?;
        let steps = self.steps.iter().zip(&self.acts);
        let steps = steps.filter(|(_, act)| !matches!(act, Act::Snapshot));
        let steps: Vec<(&Step, &Act)> = steps.collect();
        for (done, &(step, act)) in steps.iter().enumerate() {
            if (hands.stop)() {
                return Err(halted(done, steps.len()));
            }
            step.announce(done + 1, steps.len(), progress);
            match act {
                Act::Store(Store::Compact, _) => self.pack(step, receipt),
                Act::Store(Store::Shallow(way), _) => {
                    self.cut(*way, step, request, (progress, hands), receipt)?
                }
                _ => self.take(step, act, mover.as_mut(), hands.trash, receipt)?,
            }
        }
        Ok(())
    }
    /// Packs the store. What the `history` module refuses stays with its sentence.
    fn pack(&self, step: &Step, receipt: &mut Receipt) {
        match history::compact(&self.root) {
            Ok(packed) => {
                freed(packed.before, packed.after, receipt);
                receipt.history.compact = Some(packed);
            }
            Err(failure) => {
                receipt.kept.push(stay(step, failure));
                receipt.missed = true;
            }
        }
    }
    /// Cuts the history. When the cut did not happen, the history is whole: the step stays
    /// with the module's sentence, and the pack ticked beside it runs after all. When it
    /// failed after the boundary was drawn, the run stops there, and the receipt says where
    /// the history is.
    fn cut(
        &self,
        way: Way,
        step: &Step,
        request: &Request,
        (progress, hands): (&mut (dyn Write + Send), &Hands),
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let began = crate::model::now();
        let failure = match (hands.cut)(way, progress) {
            Ok(cut) => {
                freed(cut.before, cut.after, receipt);
                let checked = true;
                receipt.history.shallow = Some(Shallow { cut, checked });
                return Ok(());
            }
            Err(failure) => failure,
        };
        receipt.missed = true;
        // The note in the store says whether the boundary stayed drawn, and where to. A note
        // older than this cut is another cut's: this one drew nothing.
        let left = history::look(&self.root, request.config, Depth::Quick, &self.others);
        let store = match left {
            Ok(Some(store)) => store,
            _ => return Err(failure),
        };
        if let (Some(true), Some(note)) = (store.shallow, store.cut)
            && note.time >= began
        {
            let cut = Cut {
                way: note.way,
                before: None,
                after: store.bytes,
                commits_before: note.commits,
                snapshots: note.snapshots,
            };
            let checked = false;
            receipt.history.shallow = Some(Shallow { cut, checked });
            // The pack ticked beside the cut was left to it, and the cut did not get that far.
            for kept in receipt.kept.iter_mut().filter(|kept| kept.reason == PACKED) {
                kept.reason = UNPACKED.into();
            }
            return Err(failure);
        }
        // A cut the owner stopped is a stop of the run: the pack ticked beside it does not run.
        let stopped = failure.kind() == io::ErrorKind::Interrupted || (hands.stop)();
        // Nothing was packed for the cut that did not happen.
        receipt.kept.retain(|kept| kept.reason != PACKED);
        receipt.kept.push(stay(step, failure));
        if stopped {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Остановлено по вашей команде на обрезке истории: история осталась целиком, \
                 хранилище не упаковано.",
            ));
        }
        if let Some(pack) = &self.fallback {
            self.pack(pack, receipt);
        }
        Ok(())
    }
    /// The snapshot is taken and proven, and the project is looked at once more: everything the
    /// owner confirmed must still be exactly so.
    fn secure(
        &self,
        request: &Request,
        choice: &Choice,
        progress: &mut (dyn Write + Send),
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let excluded = self.archive.excluded.iter();
        let excluded: Vec<PathBuf> = excluded.map(|e| e.path.clone()).collect();
        let saved = vault::backup(
            request.config,
            &Backup {
                project: &self.root,
                excludes: &excluded,
                volumes: &[],
                label: Some(LABEL),
            },
            progress,
        )?;
        receipt.snapshots = saved.ids().into_iter().map(str::to_owned).collect();
        receipt.backup = Some(saved);
        if receipt.snapshots.len() != 1 {
            return Err(io::Error::other(
                "Архив не сохранил снимок папки. Ничего не удалено.",
            ));
        }
        let ids: Vec<&str> = receipt.snapshots.iter().map(String::as_str).collect();
        receipt.verified = vault::prove(request.config, &ids)?;
        let now = Plan::of(request, choice)?;
        if now.token == self.token {
            return Ok(());
        }
        let blocker = now.blockers.first().map(|blocker| blocker.reason.as_str());
        Err(io::Error::other(format!(
            "Пока шёл снимок, проект изменился. {} Ничего не удалено.",
            blocker.unwrap_or("Запросите план заново.")
        )))
    }
    fn take(
        &self,
        step: &Step,
        act: &Act,
        mover: Option<&mut Mover>,
        trash: &dyn Fn(&Path) -> io::Result<Outcome>,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let path = step.path.as_deref();
        let at = |failure: io::Error| match path {
            Some(path) => io::Error::other(format!("{}: {failure}", path.display())),
            None => failure,
        };
        // What left the disk counts as soon as it left, whatever comes after.
        let freed = |receipt: &mut Receipt| {
            receipt.freed = receipt.freed.zip(step.bytes).map(|(sum, b)| sum + b);
        };
        match act {
            // Taken and proven before the first step.
            Act::Snapshot => {}
            Act::Remove(ticket) => {
                worktrees::remove(ticket).map_err(at)?;
                receipt.removed.push(Removed {
                    kind: step.kind,
                    name: step.name.clone(),
                    path: step.path.clone(),
                });
                freed(receipt);
            }
            Act::Discard(ticket) => {
                let (moved, forgotten) = worktrees::discard(ticket, trash).map_err(at)?;
                receipt.moved.extend(moved.into_moved());
                freed(receipt);
                forgotten.map_err(|failure| {
                    at(io::Error::other(format!(
                        "папка в Корзине, но Git не забыл рабочую копию ({failure}). \
                         Выполните git worktree prune в основной копии."
                    )))
                })?;
            }
            // Carried out by `store`.
            Act::Store(..) => {}
            Act::Trash { unlock, token } => {
                let lost = || io::Error::other("План не сошёлся с тем, что есть.");
                let (path, mover) = (path.ok_or_else(lost)?, mover.ok_or_else(lost)?);
                // Through the run's own hands: a test's Trash serves every step.
                let moved = mover.recycle(path, *unlock, token, trash);
                receipt.moved.extend(moved.map_err(at)?.into_moved());
                freed(receipt);
            }
        }
        Ok(())
    }
}
