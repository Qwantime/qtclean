//! Laying the facts of one look out as a plan: the steps in the order they run, what stays
//! and what stands in the way. This reads nothing and changes nothing.
use super::{
    facts::{Docker, Facts},
    plan::{Act, Archive, Excluded, Kind, Place, Plan},
};
use crate::docker::compose::{self, Estate};

/// What a container wrote outside its volumes goes with it and is in no snapshot. A container
/// that has merely run leaves kilobytes there. From a megabyte on it may be data, and only
/// the owner can tell.
const OWN_FILES: u64 = 1_000_000;

impl Plan {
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
    /// The snapshot and the project's Docker objects, and what about them stands in the way.
    fn docker(&mut self, estate: Estate) {
        for intruder in &estate.intruders {
            self.block(
                intruder,
                "Удалите этот контейнер или уберите у него привязку к папке",
            );
        }
        let containers = estate.members.iter();
        for container in containers.filter(|m| m.kind == compose::Kind::Container) {
            let name = &container.name;
            if container.running && container.transient {
                self.block(
                    format!(
                        "Контейнер {name} запущен с автоудалением: остановка стёрла бы его \
                         вместе с безымянными томами ещё до снимка."
                    ),
                    "Дождитесь, пока он завершится, или остановите его сами",
                );
            }
            let unsaved = match container.bytes {
                Some(own) if own < OWN_FILES => continue,
                Some(_) => format!(
                    "Контейнер {name} хранит больше мегабайта своих файлов вне томов: в снимок \
                     они не попадут и пропадут вместе с ним."
                ),
                None => format!(
                    "Docker не сказал, сколько своих файлов контейнер {name} хранит вне томов: \
                     в снимок они не попадут."
                ),
            };
            self.block(
                unsaved,
                "Сохраните из него нужное (docker cp, docker export) или удалите контейнер сами",
            );
        }
        let volumes = estate.members.iter();
        let volumes = volumes.filter(|member| member.kind == compose::Kind::Volume);
        self.archive.volumes = volumes.map(|volume| volume.id.clone()).collect();
        self.snapshot(estate.members.iter().any(|member| member.running));
        for member in estate.members {
            let effect = match (member.kind, member.running) {
                (compose::Kind::Container, true) => {
                    "Остановить и удалить контейнер вместе с тем, что он записал вне томов."
                }
                (compose::Kind::Container, false) => {
                    "Удалить остановленный контейнер вместе с тем, что он записал вне томов."
                }
                (compose::Kind::Volume, _) => {
                    "Удалить том после проверенного снимка. В Docker он не восстановится, копия \
                     остаётся в архиве."
                }
                (compose::Kind::Image, _) => "Удалить образ. Его вернёт сборка или загрузка.",
                (compose::Kind::Network, _) => "Удалить сеть проекта Compose.",
            };
            let (kind, place) = (member.kind.into(), Place::Name(member.name.clone()));
            self.step(kind, place, member.bytes, effect, Act::Docker(member));
        }
        for kept in estate.kept {
            self.stay(kept.kind.into(), kept.name, kept.reason);
        }
    }

    /// The project as it stands now, and what removing it would do.
    pub(super) fn look(request: &super::Request) -> std::io::Result<Self> {
        super::facts::observe(request).map(Self::compose)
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
                "Хранилище архива или папка QtClean лежит внутри папки проекта и ушло бы в \
                 Корзину вместе с ней.",
                "Перенесите их в другое место",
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
            Docker::Absent => Estate::default(),
            Docker::Stopped { listed: false } => {
                let reason = "Docker не запущен: его объекты не проверялись и останутся как есть.";
                plan.stay(Kind::Docker, "Docker", reason);
                Estate::default()
            }
            Docker::Stopped { listed: true } => {
                plan.block(
                    "Docker не запущен, а за проектом числятся его объекты: их тома не попали бы \
                     в снимок.",
                    "Запустите Docker Desktop",
                );
                Estate::default()
            }
        };
        plan.docker(estate);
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
                "В Корзину: остаток вне папки проекта под идентификатором, который проект \
                 объявляет своим.",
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
}
