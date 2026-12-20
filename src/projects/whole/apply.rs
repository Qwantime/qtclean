//! Carrying out a confirmed plan. Until the snapshot is proven, everything done can be undone:
//! containers stopped for it are started again. Without a snapshot nothing is stopped; an
//! export that stands in for it is read whole as the first step. After that each step removes
//! one thing, the first failure stops the run, and the folder goes last, so a failure leaves
//! it in place.
use super::{
    Request,
    keep::{self, Given, Keep, Proven, Reading},
    plan::{Act, Plan, Stay, Step},
};
use crate::{
    cleanup::{Outcome, Transfer},
    disk,
    docker::compose::{Member, Remover},
    host::Activity,
    owner,
    projects::sheet::{self, Removed},
    vault::{self, Backup, BackupReport, Verified, process::Between},
};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

/// How the snapshots are marked in the archive.
const LABEL: &str = "перед удалением проекта";
const IN_USE: &str = "Процесс использует файлы или рабочую папку проекта.";

/// What was done, in the order it was done.
#[derive(Serialize)]
pub struct Receipt {
    project: String,
    root: PathBuf,
    /// What stood in for the project: `archive`, `none` or `export`.
    keep: Keep,
    /// The repository the snapshots are in.
    archive: Option<String>,
    /// The export that stood in for the snapshot, read whole before the first removal.
    export: Option<Proven>,
    /// Full ids of the snapshots taken: the folder first, then one per volume.
    snapshots: Vec<String>,
    backup: Option<BackupReport>,
    /// One proof per snapshot: restic listed it, walked it and read all of its data back.
    verified: Vec<Verified>,
    removed: Vec<Removed>,
    /// Moves to the Trash, each with the place the Finder gave the object.
    moved: Vec<Transfer>,
    kept: Vec<Stay>,
    /// Why the run did not finish. The project folder is then still in place.
    stopped: Option<String>,
    /// Every step was done.
    done: bool,
    /// Containers stopped for the snapshot and started again, because the run ended before
    /// its first step.
    restarted: Vec<String>,
}

/// The container engine as a run needs it. A test gives its own.
pub(super) trait Dock {
    fn stop(&self, container: &Member) -> io::Result<()>;
    fn start(&self, container: &Member) -> io::Result<()>;
    /// `Some` is the engine's reason to keep the object.
    fn remove(&self, member: &Member) -> io::Result<Option<String>>;
}
impl Dock for Remover {
    fn stop(&self, container: &Member) -> io::Result<()> {
        Remover::stop(self, container)
    }
    fn start(&self, container: &Member) -> io::Result<()> {
        Remover::start(self, container)
    }
    fn remove(&self, member: &Member) -> io::Result<Option<String>> {
        Remover::remove(self, member)
    }
}
/// The snapshots' ids and the archive's report of them.
pub(super) type Saved = (Vec<String>, Option<BackupReport>);
/// What a run does with its own hands. A test gives its own.
pub(super) struct Hands<'a> {
    pub docker: Option<&'a dyn Dock>,
    /// Saves the folder and the volumes.
    pub save: &'a dyn Fn(&mut (dyn Write + Send)) -> io::Result<Saved>,
    /// Reads every snapshot back.
    pub prove: &'a dyn Fn(&[&str]) -> io::Result<Vec<Verified>>,
    /// Looks at the project once more, given the export the run proved. An error says what
    /// changed.
    pub relook: &'a dyn Fn(Option<Given>) -> io::Result<()>,
    /// Reads an export file whole, and stops early when the owner asks.
    pub read: &'a dyn Fn(&Path) -> io::Result<Reading>,
    /// The owner asked the run to stop: it ends before the next step.
    pub stop: &'a dyn Fn() -> bool,
}

#[cfg(target_os = "macos")]
fn trash(path: &Path) -> io::Result<Outcome> {
    let target = crate::cleanup::mac_trash(path)?;
    Ok(Outcome::single(path.into(), target))
}
#[cfg(not(target_os = "macos"))]
fn trash(_: &Path) -> io::Result<Outcome> {
    Err(io::Error::other(
        "Системная Корзина пока доступна на macOS.",
    ))
}
fn idle(root: &Path) -> io::Result<()> {
    if Activity::observe()?.uses(root) {
        return Err(io::Error::other(IN_USE));
    }
    Ok(())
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
        if self.token.as_deref() != Some(token) {
            return Err(io::Error::other(
                "Проект изменился после показа плана. Запросите план заново.",
            ));
        }
        Ok(())
    }
    /// A container of the project that runs in `now` and should not. After a snapshot none
    /// may run: they were stopped for it. Without one, the run stops and removes those that ran
    /// in the plan, and one that has started since is a change.
    pub(super) fn awoke(&self, now: &Plan) -> bool {
        let ran = |id: &str| self.members().iter().any(|m| m.id == id && m.running);
        let running = now.members().into_iter().filter(|member| member.running);
        let awoke = |member: &&Member| self.keep == Keep::Archive || !ran(&member.id);
        running.into_iter().any(|member| awoke(&member))
    }
    fn members(&self) -> Vec<&Member> {
        let members = self.acts.iter().filter_map(|act| match act {
            Act::Docker(member) => Some(member),
            _ => None,
        });
        members.collect()
    }

    pub(super) fn carry_out(
        &self,
        request: &Request,
        progress: &mut (dyn Write + Send),
    ) -> Receipt {
        let mut receipt = self.blank();
        // From here on a request to stop ends the run between two steps, not in one.
        let between = Between::start();
        let remover = match self.members().is_empty() {
            true => None,
            false => match Remover::connect() {
                Ok(remover) => Some(remover),
                Err(failure) => {
                    receipt.stopped = Some(failure.to_string());
                    return receipt;
                }
            },
        };
        let save = |progress: &mut (dyn Write + Send)| {
            let excluded = self.archive.excluded.iter();
            let excluded: Vec<PathBuf> = excluded.map(|e| e.path.clone()).collect();
            let backup = Backup {
                project: &self.root,
                excludes: &excluded,
                volumes: &self.archive.volumes,
                label: Some(LABEL),
            };
            let saved = vault::backup(request.config, &backup, progress)?;
            let ids = saved.ids().into_iter().map(str::to_owned).collect();
            Ok((ids, Some(saved)))
        };
        let prove = |ids: &[&str]| vault::prove(request.config, ids);
        // The snapshot or the reading of the export took a while. The look that made the plan
        // is taken once more: everything the owner confirmed must still be exactly so, nothing
        // may block the removal now, and no container may have come back to write past it.
        let relook = |given: Option<Given>| {
            let now = Self::look(request, Some(&self.keep), given)?;
            if now.token == self.token && !self.awoke(&now) {
                return Ok(());
            }
            let blocker = now.blockers.first().map(|blocker| blocker.reason.as_str());
            let while_ = match self.keep {
                Keep::Export(_) => "Пока читалась выгрузка",
                Keep::Archive | Keep::Nothing => "Пока шёл снимок",
            };
            Err(io::Error::other(format!(
                "{while_}, проект изменился. {} Ничего не удалено.",
                blocker.unwrap_or("Запросите план заново.")
            )))
        };
        let stop = || between.asked();
        let read = |file: &Path| keep::read(file, &stop);
        let hands = Hands {
            docker: remover.as_ref().map(|remover| remover as &dyn Dock),
            save: &save,
            prove: &prove,
            relook: &relook,
            read: &read,
            stop: &stop,
        };
        self.carry_out_with(request, progress, &hands)
    }
    /// The receipt of a run that has done nothing yet.
    fn blank(&self) -> Receipt {
        let archive = (self.keep == Keep::Archive).then(|| self.archive.repo.clone());
        Receipt {
            project: self.project.clone(),
            root: self.root.clone(),
            keep: self.keep.clone(),
            archive: archive.flatten(),
            export: None,
            snapshots: vec![],
            backup: None,
            verified: vec![],
            removed: vec![],
            moved: vec![],
            kept: self.stays.clone(),
            stopped: None,
            done: false,
            restarted: vec![],
        }
    }
    /// `carry_out` with these hands.
    pub(super) fn carry_out_with(
        &self,
        request: &Request,
        progress: &mut (dyn Write + Send),
        hands: &Hands,
    ) -> Receipt {
        let mut receipt = self.blank();
        let done = self.run(request, progress, hands, &mut receipt);
        receipt.stopped = done.err().map(|failure| failure.to_string());
        receipt.done = receipt.stopped.is_none();
        receipt
    }
    fn run(
        &self,
        request: &Request,
        progress: &mut (dyn Write + Send),
        hands: &Hands,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let steps = self.steps.iter().zip(&self.acts);
        let steps = steps.filter(|(_, act)| !matches!(act, Act::Snapshot));
        let steps: Vec<(&Step, &Act)> = steps.collect();
        // Until the first step everything can be undone: whatever ends the run by then, a
        // failure or the owner's stop, the containers stopped for the snapshot go back to work.
        let mut halted = Vec::new();
        let secured = match self.keep {
            Keep::Archive => self.secure(progress, hands, &mut halted, receipt),
            Keep::Nothing | Keep::Export(_) => Ok(()),
        };
        let before = secured.and_then(|()| match (hands.stop)() {
            true => Err(sheet::halted(0, steps.len())),
            false => Ok(()),
        });
        if let Err(failure) = before {
            return Err(restart(failure, &halted, hands.docker, receipt));
        }
        // Until a step removes something, nothing is removed, and a stop says so.
        let mut removing = false;
        for (done, &(step, act)) in steps.iter().enumerate() {
            if done > 0 && (hands.stop)() {
                let halted = sheet::halted(done, steps.len());
                return Err(match removing {
                    true => halted,
                    false => io::Error::new(halted.kind(), format!("{halted} Ничего не удалено.")),
                });
            }
            step.announce(done + 1, steps.len(), progress);
            let export = matches!(act, Act::Export { .. });
            let taken = self.take(step, act, request, hands, receipt);
            if export && taken.is_err() && (hands.stop)() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Остановлено по вашей команде до первого удаления. Ничего не удалено.",
                ));
            }
            taken?;
            // The export was read whole, which takes a while: what it stands for is looked at
            // once more before the first removal, with the manifest that was read.
            if export {
                let proven = receipt.export.as_ref();
                (hands.relook)(proven.map(|proven| (&proven.manifest, proven.sha256.as_str())))?;
            }
            removing |= !export;
        }
        Ok(())
    }
    /// Everything that comes before the first removal: the containers that could still write
    /// are stopped, the snapshot is taken and proven, and the project is looked at once more.
    /// A stop asked for meanwhile ends it.
    fn secure<'a>(
        &'a self,
        progress: &mut (dyn Write + Send),
        hands: &Hands,
        halted: &mut Vec<&'a Member>,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let early = || sheet::halted(0, 1);
        for container in self.members().into_iter().filter(|member| member.running) {
            if (hands.stop)() {
                return Err(early());
            }
            hands.docker.ok_or_else(lost)?.stop(container)?;
            halted.push(container);
        }
        if (hands.stop)() {
            return Err(early());
        }
        let (ids, backup) = (hands.save)(progress)?;
        (receipt.snapshots, receipt.backup) = (ids, backup);
        if receipt.snapshots.len() != 1 + self.archive.volumes.len() {
            return Err(io::Error::other(
                "Архив сохранил не все тома проекта. Ничего не удалено.",
            ));
        }
        let ids: Vec<&str> = receipt.snapshots.iter().map(String::as_str).collect();
        receipt.verified = (hands.prove)(&ids)?;
        (hands.relook)(None)
    }
    fn take(
        &self,
        step: &Step,
        act: &Act,
        request: &Request,
        hands: &Hands,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let docker = hands.docker;
        let moved = match (act, &step.path) {
            // Taken and proven before the first step.
            (Act::Snapshot, _) => return Ok(()),
            (Act::Export { sha256 }, Some(file)) => {
                let planned = self.export.as_ref().and_then(|e| e.manifest.as_ref());
                let reading = (hands.read)(file)?;
                receipt.export = Some(keep::prove(reading, file, sha256, planned)?);
                return Ok(());
            }
            (Act::Checkout { .. }, Some(path)) if disk::physical(path) => {
                idle(path)?;
                Some(trash(path)?)
            }
            (Act::Docker(member), _) => {
                if let Some(reason) = docker.ok_or_else(lost)?.remove(member)? {
                    receipt.kept.push(Stay {
                        kind: step.kind,
                        name: member.name.clone(),
                        reason: format!("Docker оставил образ: {reason}"),
                    });
                    return Ok(());
                }
                None
            }
            (Act::Worktree(ticket), _) => {
                crate::worktrees::remove(ticket)?;
                None
            }
            (Act::Trash { unlock, token }, Some(path)) => {
                let (report, scan, home) = (request.report, request.scan, request.home);
                let moved = owner::recycle(report, scan, path, home, *unlock, token);
                Some(moved.map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?)
            }
            (Act::Folder, _) if disk::physical(&self.root) => {
                idle(&self.root)?;
                Some(trash(&self.root)?)
            }
            _ => return Err(lost()),
        };
        match moved {
            Some(outcome) => receipt.moved.extend(outcome.into_moved()),
            None => receipt.removed.push(Removed {
                kind: step.kind,
                name: step.name.clone(),
                path: step.path.clone(),
            }),
        }
        Ok(())
    }
}
/// Starts again the containers stopped for the snapshot, and says so after the reason the run
/// ended: the receipt names those that run again and those that stayed stopped.
fn restart(
    failure: io::Error,
    halted: &[&Member],
    docker: Option<&dyn Dock>,
    receipt: &mut Receipt,
) -> io::Error {
    let (mut started, mut idle) = (Vec::new(), Vec::new());
    for container in halted {
        let name = container.name.clone();
        match docker.map(|docker| docker.start(container)) {
            Some(Ok(())) => started.push(name),
            _ => idle.push(name),
        }
    }
    let mut said = failure.to_string();
    if !started.is_empty() {
        said += &format!(
            " Контейнеры, остановленные для снимка, снова запущены: {}.",
            started.join(", ")
        );
    }
    if !idle.is_empty() {
        said += &format!(" Контейнеры остались остановленными: {}.", idle.join(", "));
    }
    receipt.restarted = started;
    io::Error::new(failure.kind(), said)
}
/// A step that has nothing to act on: the plan and the run disagree.
fn lost() -> io::Error {
    io::Error::other("План не сошёлся с тем, что есть. Запросите план заново.")
}
