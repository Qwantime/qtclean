//! Carrying out a confirmed plan. Until the snapshot is proven, everything done can be undone:
//! containers stopped for it are started again. After that each step removes one thing, the
//! first failure stops the run, and the folder goes last, so a failure leaves it in place.
use super::{
    Request,
    plan::{Act, Kind, Plan, Stay, Step},
};
use crate::{
    cleanup::{Outcome, Transfer},
    disk,
    docker::compose::{self, Member, Remover, Seen},
    host::Activity,
    owner,
    vault::{self, Backup, BackupReport, Verified},
};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// How the snapshots are marked in the archive.
const LABEL: &str = "перед удалением проекта";
const IN_USE: &str = "Процесс использует файлы или рабочую папку проекта.";

#[derive(Serialize)]
struct Removed {
    kind: Kind,
    name: Option<String>,
    path: Option<PathBuf>,
}
/// What was done, in the order it was done.
#[derive(Serialize)]
pub struct Receipt {
    project: String,
    root: PathBuf,
    /// The repository the snapshots are in.
    archive: Option<String>,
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
    fn members(&self) -> Vec<&Member> {
        let members = self.steps.iter().filter_map(|step| match &step.act {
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
        let mut receipt = Receipt {
            project: self.project.clone(),
            root: self.root.clone(),
            archive: self.archive.repo.clone(),
            snapshots: vec![],
            backup: None,
            verified: vec![],
            removed: vec![],
            moved: vec![],
            kept: self.stays.clone(),
            stopped: None,
        };
        let done = self.run(request, progress, &mut receipt);
        receipt.stopped = done.err().map(|failure| failure.to_string());
        receipt
    }
    fn run(
        &self,
        request: &Request,
        progress: &mut (dyn Write + Send),
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let members = self.members();
        let docker = match members.is_empty() {
            true => None,
            false => Some(Remover::connect()?),
        };
        let mut halted = Vec::new();
        let secured = self.secure(request, progress, docker.as_ref(), &mut halted, receipt);
        if let Err(failure) = secured {
            // Nothing has been removed yet, so the containers go back to work.
            let start = |container: &&Member| docker.as_ref().map(|d| d.start(container));
            let idle = halted.iter().filter(|c| !matches!(start(c), Some(Ok(()))));
            let idle: Vec<&str> = idle.map(|container| container.name.as_str()).collect();
            return Err(match idle.is_empty() {
                true => failure,
                false => io::Error::other(format!(
                    "{failure} Контейнеры остались остановленными: {}.",
                    idle.join(", ")
                )),
            });
        }
        self.steps
            .iter()
            .try_for_each(|step| self.take(step, request, docker.as_ref(), receipt))
    }
    /// Everything that comes before the first removal: the containers that could still write
    /// are stopped, the snapshot is taken and proven, and the project is looked at once more.
    fn secure<'a>(
        &'a self,
        request: &Request,
        progress: &mut (dyn Write + Send),
        docker: Option<&Remover>,
        halted: &mut Vec<&'a Member>,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let members = self.members();
        for container in members.into_iter().filter(|member| member.running) {
            docker.ok_or_else(lost)?.stop(container)?;
            halted.push(container);
        }
        let excluded = self.archive.excluded.iter();
        let excluded: Vec<PathBuf> = excluded.map(|e| e.path.clone()).collect();
        let saved = vault::backup(
            request.config,
            &Backup {
                project: &self.root,
                excludes: &excluded,
                volumes: &self.archive.volumes,
                label: Some(LABEL),
            },
            progress,
        )?;
        receipt.snapshots = saved.ids().into_iter().map(str::to_owned).collect();
        receipt.backup = Some(saved);
        if receipt.snapshots.len() != 1 + self.archive.volumes.len() {
            return Err(io::Error::other(
                "Архив сохранил не все тома проекта. Ничего не удалено.",
            ));
        }
        let ids: Vec<&str> = receipt.snapshots.iter().map(String::as_str).collect();
        receipt.verified = vault::prove(request.config, &ids)?;
        // The snapshot took a while. What it was taken of must still be as the plan saw it,
        // and no container may have come back to write past the snapshot.
        idle(&self.root)?;
        let planned = self.members();
        if planned.is_empty() {
            return Ok(());
        }
        let Seen::Listed(now) = compose::survey(&self.root)? else {
            return Err(io::Error::other(
                "Docker перестал отвечать. Ничего не удалено.",
            ));
        };
        let set = |members: &[&Member]| -> BTreeSet<(compose::Kind, String)> {
            members.iter().map(|m| (m.kind, m.id.clone())).collect()
        };
        let seen: Vec<&Member> = now.members.iter().collect();
        if set(&seen) != set(&planned) || seen.iter().any(|member| member.running) {
            return Err(io::Error::other(
                "Состав или состояние объектов Docker проекта изменились, пока шёл снимок. \
                 Ничего не удалено.",
            ));
        }
        Ok(())
    }
    fn take(
        &self,
        step: &Step,
        request: &Request,
        docker: Option<&Remover>,
        receipt: &mut Receipt,
    ) -> io::Result<()> {
        let moved = match (&step.act, &step.path) {
            // Taken and proven before the first step.
            (Act::Snapshot, _) => return Ok(()),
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
/// A step that has nothing to act on: the plan and the run disagree.
fn lost() -> io::Error {
    io::Error::other("План не сошёлся с тем, что есть. Запросите план заново.")
}
