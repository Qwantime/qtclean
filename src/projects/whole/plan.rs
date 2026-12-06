//! The plan: the facts of one look laid out as the steps the removal will take, what stays
//! and what stands in the way. Composing it reads nothing and changes nothing.
use super::{
    facts::{Docker, Facts},
    git::Git,
};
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

const REPLAN: &str = "затем запросите план заново";

impl Plan {
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
    fn block(&mut self, reason: impl Into<String>, lift: &str) {
        self.blockers.push(Blocker {
            reason: reason.into(),
            lift: format!("{lift}, {REPLAN}."),
        });
    }
    fn stay(&mut self, kind: Kind, name: impl Into<String>, reason: impl Into<String>) {
        self.stays.push(Stay {
            kind,
            name: name.into(),
            reason: reason.into(),
        });
    }
    fn step(&mut self, kind: Kind, place: Place, bytes: Option<u64>, effect: &str, act: Act) {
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
    fn snapshot(&mut self, halted: bool) {
        let mut effect = match self.archive.volumes.len() {
            0 => "Папка проекта сохраняется в архив.".to_owned(),
            volumes => format!("Папка проекта и тома Docker ({volumes}) сохраняются в архив."),
        };
        effect += " До первого удаления снимок читается обратно и сверяется.";
        if !self.archive.excluded.is_empty() {
            effect += &format!(
                " В снимок не входят папки, которые вернёт установка или сборка: {}.",
                self.archive.excluded.len()
            );
        }
        if halted {
            effect += " Работающие контейнеры проекта останавливаются до снимка.";
        }
        let repo = self.archive.repo.clone().unwrap_or_default();
        self.step(
            Kind::Snapshot,
            Place::Path(repo.into()),
            None,
            &effect,
            Act::Snapshot,
        );
    }

    pub(super) fn compose(facts: Facts) -> Self {
        let name = facts.root.file_name().map_or_else(
            || facts.root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let excluded = facts.excluded.into_iter();
        let mut plan = Self {
            project: name,
            root: facts.root,
            bytes: facts.bytes,
            git: facts.git,
            archive: Archive {
                configured: facts.archive.configured,
                reachable: facts.archive.reachable,
                repo: facts.archive.repo.clone(),
                problem: facts.archive.problem.clone(),
                excluded: excluded
                    .map(|(path, bytes)| Excluded { path, bytes })
                    .collect(),
                volumes: vec![],
            },
            steps: vec![],
            stays: vec![],
            blockers: vec![],
            token: None,
        };
        if !facts.archive.configured {
            plan.block(
                "Архив не настроен: снимок проекта некуда сохранить.",
                "Настройте хранилище архива в QtClean",
            );
        } else if !facts.archive.reachable {
            let problem = facts.archive.problem.as_deref().unwrap_or_default();
            plan.block(
                format!("Архив недоступен. {problem}"),
                "Подключите диск с хранилищем или настройте архив заново",
            );
        } else if facts.archive_inside {
            plan.block(
                "Хранилище архива лежит внутри папки проекта и ушло бы в Корзину вместе с ней.",
                "Перенесите хранилище в другое место и настройте архив на него",
            );
        }
        if facts.busy {
            plan.block(
                "Процесс использует файлы или рабочую папку проекта.",
                "Закройте программы, которые работают в папке: терминал, редактор, сервер \
                 разработки",
            );
        }
        if let Some(other) = &facts.dependant {
            plan.block(
                format!(
                    "На папку ссылается манифест другого проекта: {}.",
                    other.display()
                ),
                "Уберите из него зависимость по пути в эту папку",
            );
        }
        let estate = match facts.docker {
            Docker::Listed(estate) => estate,
            Docker::Absent => Default::default(),
            Docker::Stopped { listed: false } => {
                let reason = "Docker не запущен: его объекты не проверялись и останутся как есть.";
                plan.stay(Kind::Docker, "Docker", reason);
                Default::default()
            }
            Docker::Stopped { listed: true } => {
                plan.block(
                    "Docker не запущен, а за проектом числятся его объекты: их тома не попали бы \
                     в снимок.",
                    "Запустите Docker Desktop",
                );
                Default::default()
            }
        };
        for intruder in &estate.intruders {
            plan.block(
                intruder,
                "Удалите этот контейнер или уберите у него привязку к папке",
            );
        }
        let volumes = estate
            .members
            .iter()
            .filter(|m| m.kind == compose::Kind::Volume);
        plan.archive.volumes = volumes.map(|volume| volume.id.clone()).collect();
        plan.snapshot(estate.members.iter().any(|member| member.running));
        for member in estate.members {
            let effect = match (member.kind, member.running) {
                (compose::Kind::Container, true) => "Остановить и удалить контейнер.",
                (compose::Kind::Container, false) => "Удалить остановленный контейнер.",
                (compose::Kind::Volume, _) => {
                    "Удалить том после проверенного снимка. В Docker он не восстановится, копия \
                     остаётся в архиве."
                }
                (compose::Kind::Image, _) => "Удалить образ. Его вернёт сборка или загрузка.",
                (compose::Kind::Network, _) => "Удалить сеть проекта Compose.",
            };
            let (kind, place) = (member.kind.into(), Place::Name(member.name.clone()));
            plan.step(kind, place, member.bytes, effect, Act::Docker(member));
        }
        for kept in estate.kept {
            plan.stay(kept.kind.into(), kept.name, kept.reason);
        }
        for checkout in facts.worktrees {
            match checkout.ticket {
                Some(ticket) => plan.step(
                    Kind::Worktree,
                    Place::Path(checkout.path),
                    None,
                    "Убрать рабочую копию Git (git worktree remove): она чистая и слита в основную.",
                    Act::Worktree(ticket),
                ),
                None => plan.block(
                    format!(
                        "Рабочая копия Git {} осталась бы без репозитория, а она не чистая или не \
                         слита. {}",
                        checkout.path.display(),
                        checkout.facts.join(" ")
                    ),
                    "Сохраните её изменения и слейте их в основную копию либо удалите её сами",
                ),
            }
        }
        let outside = [
            (
                Kind::Leftover,
                facts.leftovers,
                false,
                "В Корзину: остаток вне папки проекта, названный её именем.",
            ),
            (
                Kind::SessionLog,
                facts.sessions,
                true,
                "В Корзину: журнал сессий агента. Он под замком, это подтверждение снимает замок.",
            ),
        ];
        for (kind, objects, unlock, effect) in outside {
            for object in objects {
                match object.token {
                    Some(token) => plan.step(
                        kind,
                        Place::Path(object.path),
                        object.bytes,
                        effect,
                        Act::Trash { unlock, token },
                    ),
                    None => plan.stay(
                        kind,
                        object.path.display().to_string(),
                        object
                            .reason
                            .unwrap_or_else(|| "Движок не отпускает объект.".into()),
                    ),
                }
            }
        }
        plan.step(
            Kind::Folder,
            Place::Path(plan.root.clone()),
            plan.bytes,
            "В Корзину, последним шагом.",
            Act::Folder,
        );
        if plan.blockers.is_empty() {
            plan.token = Some(plan.seal(&facts.scan, &facts.project, &facts.stamp, &facts.archive));
        }
        plan
    }
    /// Everything the confirmation is given for: the inventory, the project, the state of the
    /// folder and of Git, the archive, and every object with the proof of its own state.
    fn seal(&self, scan: &str, project: &str, stamp: &str, archive: &Readiness) -> String {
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
/// A step names a Docker object, or a path on the disk.
enum Place {
    Name(String),
    Path(PathBuf),
}
