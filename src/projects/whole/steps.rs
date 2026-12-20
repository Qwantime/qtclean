//! Laying the facts of one look out as a plan: the steps in the order they run, what stays
//! and what stands in the way. This reads nothing and changes nothing.
use super::{
    facts::{Checkout, Docker, Facts},
    keep::{Given, Keep, Keeping},
    plan::{Act, Archive, Checked, Excluded, Kind, Place, Plan},
    standin::RESTING,
    text,
};
use crate::{
    docker::compose::{self, Estate},
    projects::sheet::shown,
};

/// What a container wrote outside its volumes goes with it and is in no snapshot. A container
/// that has merely run leaves kilobytes there. From a megabyte on it may be data, and only
/// the owner can tell.
const OWN_FILES: u64 = 1_000_000;
const NO_SNAPSHOT: &str = "Без снимка объекты Docker остаются на месте.";
const STOPPED: &str = "Docker не запущен: его объекты не проверялись и останутся как есть.";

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
    /// What stands in for the project's Docker objects, the objects themselves, and what
    /// about them stands in the way. Without a snapshot every object stays.
    fn docker(&mut self, estate: Estate) {
        for intruder in &estate.intruders {
            self.block(
                intruder,
                "Удалите этот контейнер или уберите у него привязку к папке",
            );
        }
        if self.keep == Keep::Nothing {
            for member in estate.members {
                self.stay(member.kind.into(), member.name, NO_SNAPSHOT);
            }
            for kept in estate.kept {
                self.stay(kept.kind.into(), kept.name, kept.reason);
            }
            return;
        }
        // The volumes an export holds; a snapshot holds them all.
        let held = self.export.as_ref().map(|export| export.volumes.clone());
        let (outside, lost) = match held {
            Some(_) => ("в выгрузке их нет", "в выгрузке их нет, и они пропадут"),
            None => (
                "в снимок они не попадут",
                "в снимок они не попадут и пропадут",
            ),
        };
        let containers = estate.members.iter();
        for container in containers.filter(|m| m.kind == compose::Kind::Container) {
            let name = &container.name;
            if container.running && container.transient {
                self.block(
                    match held {
                        Some(_) => format!(
                            "Контейнер {name} запущен с автоудалением: удаление стёрло бы его \
                             вместе с безымянными томами, а в выгрузке их нет."
                        ),
                        None => format!(
                            "Контейнер {name} запущен с автоудалением: остановка стёрла бы его \
                             вместе с безымянными томами ещё до снимка."
                        ),
                    },
                    "Дождитесь, пока он завершится, или остановите его сами",
                );
            }
            let unsaved = match container.bytes {
                Some(own) if own < OWN_FILES => continue,
                Some(_) => format!(
                    "Контейнер {name} хранит больше мегабайта своих файлов вне томов: \
                     {lost} вместе с ним."
                ),
                None => format!(
                    "Docker не сказал, сколько своих файлов контейнер {name} хранит вне томов: \
                     {outside}."
                ),
            };
            self.block(
                unsaved,
                "Сохраните из него нужное (docker cp, docker export) или удалите контейнер сами",
            );
        }
        let volumes = estate.members.iter();
        let volumes = volumes.filter(|member| member.kind == compose::Kind::Volume);
        let volumes: Vec<String> = volumes.map(|volume| volume.id.clone()).collect();
        let Some(held) = held else {
            self.archive.volumes = volumes;
            self.snapshot(estate.members.iter().any(|member| member.running));
            return self.remove(estate, None);
        };
        // A container at work that mounts a volume the export holds could write into it before
        // it goes. One that mounts none is stopped and removed by the run, as under the archive.
        let removed = |volume: &String| held.contains(volume) && volumes.contains(volume);
        let running = estate.members.iter();
        let running = running.filter(|m| m.kind == compose::Kind::Container && m.running);
        for container in running.filter(|container| container.mounts.iter().any(removed)) {
            self.block(
                format!(
                    "Контейнер {} работает: он мог изменить тома проекта после выгрузки.",
                    container.name
                ),
                RESTING,
            );
        }
        self.fresh(&estate);
        self.export_step();
        self.remove(estate, Some(&held));
    }
    /// The steps that remove the project's Docker objects. A volume an export does not hold
    /// stays.
    fn remove(&mut self, estate: Estate, held: Option<&[String]>) {
        for member in estate.members {
            let lacking = |held: &[String]| !held.contains(&member.id);
            if member.kind == compose::Kind::Volume && held.is_some_and(lacking) {
                let reason = "Тома нет в выгрузке, поэтому он остаётся на месте.";
                self.stay(Kind::Volume, member.name, reason);
                continue;
            }
            let effect = match (member.kind, member.running) {
                (compose::Kind::Container, true) => {
                    "Остановить и удалить контейнер вместе с тем, что он записал вне томов."
                }
                (compose::Kind::Container, false) => {
                    "Удалить остановленный контейнер вместе с тем, что он записал вне томов."
                }
                (compose::Kind::Volume, _) if held.is_some() => {
                    "Удалить том. Его копия — в выгрузке, из неё том можно развернуть заново."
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

    /// A linked checkout without a snapshot: a move to the Trash, unless Git locked it, its
    /// folder is gone, or the move would hit something that must stay.
    fn checkout(&mut self, checkout: Checkout) {
        let path = checkout.linked.path.display().to_string();
        let follows = "Её репозиторий уходит в Корзину вместе с проектом: чтобы работать с этой \
                       копией, верните проект из Корзины.";
        if checkout.gone {
            let reason = format!("Папки этой рабочей копии нет на месте. {follows}");
            return self.stay(Kind::Worktree, path, reason);
        }
        if checkout.linked.locked {
            let reason =
                format!("Git заблокировал эту рабочую копию (git worktree lock). {follows}");
            return self.stay(Kind::Worktree, path, reason);
        }
        if checkout.unresolved {
            let reason =
                format!("Путь рабочей копии {path} в Git не совпадает с её папкой на диске.");
            self.block(reason, "Исправьте путь рабочей копии: git worktree repair");
        }
        if checkout.elsewhere {
            let reason = format!(
                "Рабочая копия {path} лежит на другом диске, чем папка проекта: у неё своя \
                 Корзина, и перенос мог бы прерваться на полпути."
            );
            self.block(reason, "Перенесите её на диск проекта или уберите её сами");
        }
        if checkout.busy {
            let reason = format!("Процесс использует рабочую копию {path}.");
            self.block(reason, "Закройте программы, которые работают в ней");
        }
        if checkout.outside {
            let reason = format!("Рабочая копия {path} лежит вне домашней папки.");
            self.block(reason, "Перенесите её в домашнюю папку или уберите её сами");
        }
        if let Some(what) = &checkout.holds {
            let reason = format!("В рабочей копии {path} лежит {what}.");
            self.block(reason, "Перенесите это из рабочей копии");
        }
        let proof = match &checkout.linked.ticket {
            Some(ticket) => ticket.token.clone(),
            None => checkout.linked.facts.join("\n"),
        };
        self.step(
            Kind::Worktree,
            Place::Path(checkout.linked.path),
            None,
            "В Корзину: рабочая копия Git со всем, что в ней есть. Запись о ней остаётся в \
             репозитории, который уходит в Корзину вместе с папкой проекта. Чтобы вернуть, \
             верните из Корзины и папку проекта, и эту копию на прежние места.",
            Act::Checkout { proof },
        );
    }

    /// The project as it stands now, and what removing it would do with `keep` standing in.
    /// A second look is `given` the export it proved.
    pub(super) fn look(
        request: &super::Request,
        keep: Option<&Keep>,
        given: Option<Given>,
    ) -> std::io::Result<Self> {
        super::facts::observe(request, keep, given).map(Self::compose)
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
                    .map(|(path, (bytes, partial))| Excluded {
                        path,
                        bytes,
                        partial,
                    })
                    .collect(),
                volumes: vec![],
            },
            keep: facts.keep.choice(),
            export: None,
            steps: vec![],
            acts: vec![],
            stays: vec![],
            blockers: vec![],
            cautions: text::mentioned(&facts.evidence),
            checked: Checked {
                manifests: facts.evidence.searched,
                unread: facts.evidence.unread.len(),
                partial: !facts.limits.is_empty(),
            },
            limits: facts.limits.clone(),
            token: None,
        };
        let archive = plan.keep == Keep::Archive;
        if archive && !facts.archive.configured {
            plan.block(
                "Архив не настроен: снимок проекта некуда сохранить.",
                "Настройте хранилище архива в QtClean или выберите в приложении другой способ \
                 сохранить проект",
            );
        } else if archive && !facts.archive.reachable {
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
        if let Some(manifest) = &facts.evidence.dependant {
            let other = manifest.parent().unwrap_or(manifest);
            plan.block(
                format!(
                    "На папку ссылается манифест другого проекта: {}.",
                    shown(&other.display().to_string())
                ),
                "Уберите из него зависимость по пути в эту папку",
            );
        }
        if let Keeping::Export(held) = &facts.keep {
            plan.standin(held, &facts.stamp);
        }
        let estate = match facts.docker {
            Docker::Listed(estate) => estate,
            Docker::Absent => Estate::default(),
            // Without a snapshot into the archive nothing of Docker needs saving now.
            Docker::Stopped { listed } if !listed || !archive => {
                plan.stay(Kind::Docker, "Docker", STOPPED);
                Estate::default()
            }
            Docker::Stopped { .. } => {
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
            // Without a snapshot only a move to the Trash happens, to a checkout as well: Git's
            // record of it stays in the repository, which goes to the Trash with the folder.
            if plan.keep == Keep::Nothing {
                plan.checkout(checkout);
                continue;
            }
            let checkout = checkout.linked;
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
        for (kind, mut objects, unlock, effect) in outside {
            // By path, not by size: a size measured in part may come out otherwise at the
            // second look, and the order of the steps is part of the token.
            objects.sort_by(|a, b| a.path.cmp(&b.path));
            for object in objects {
                match object.token {
                    Some(token) => {
                        plan.step(
                            kind,
                            Place::Path(object.path),
                            object.bytes,
                            effect,
                            Act::Trash { unlock, token },
                        );
                        plan.at_least(object.partial);
                    }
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
            let evidence = &facts.evidence;
            let mut mentions: Vec<_> = evidence.mentions.iter().collect();
            mentions.sort();
            let mut unread: Vec<_> = evidence.unread.iter().collect();
            unread.sort();
            plan.token = Some(plan.seal(
                &facts.scan,
                &facts.project,
                &facts.stamp,
                &facts.archive,
                (&mentions, &unread),
            ));
        }
        plan
    }
}
