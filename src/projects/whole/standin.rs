//! The export that stands in for the snapshot, as the plan checks it against the project as it
//! is now: the step that names it, whether the volumes it holds are still as it holds them,
//! and what else keeps it from standing in.
use super::{
    keep::{ExportFile, Held, instant},
    plan::{Act, Kind, Place, Plan},
};
use crate::{
    docker::compose::{self, Estate},
    projects::sheet::shown,
};
use std::path::Path;

const CHANGED: &str = "Проект изменился после выгрузки.";
const AGAIN: &str = "Выгрузите его заново";
/// What lifts a blocker about a volume the export holds.
pub(super) const RESTING: &str = "Остановите контейнеры проекта и выгрузите проект заново";

impl Plan {
    /// The step that names the export in place of the snapshot.
    pub(super) fn export_step(&mut self) {
        let Some(export) = &self.export else { return };
        let (file, sha256) = (export.file.clone(), export.sha256.clone());
        self.step(
            Kind::Export,
            Place::Path(file),
            None,
            "Заменяет снимок. До первого удаления файл читается целиком и сверяется с SHA-256 \
             из заметки рядом с ним.",
            Act::Export {
                sha256: sha256.unwrap_or_default(),
            },
        );
    }
    /// A path of the project as it reads from its folder.
    fn inside(&self, path: &Path) -> String {
        shown(
            &path
                .strip_prefix(&self.root)
                .unwrap_or(path)
                .display()
                .to_string(),
        )
    }
    /// A volume the export holds goes only if the export holds it as it is now: read while no
    /// running container had it mounted, created when the export says, and mounted by no
    /// container of the project that started or ended after the export began.
    pub(super) fn fresh(&mut self, estate: &Estate) {
        let Some(export) = &self.export else {
            return;
        };
        let (mut stale, mut images) = (Vec::new(), Vec::new());
        let volumes = estate.members.iter();
        for volume in volumes.filter(|m| m.kind == compose::Kind::Volume) {
            let Some(part) = export.volume(&volume.id) else {
                continue;
            };
            let name = &volume.name;
            if part.in_use {
                stale.push(format!(
                    "Том {name} выгружен, когда к нему был подключён работающий контейнер или \
                     пока в него писали: копия могла застать данные на середине записи."
                ));
            }
            let created = |at: &Option<String>| at.as_deref().and_then(instant);
            match (created(&part.created), created(&volume.created)) {
                (Some(then), Some(now)) if then == now => {}
                (Some(_), Some(_)) => stale.push(format!(
                    "Том {name} создан не тогда, когда записано в выгрузке: это уже другой том."
                )),
                _ => stale.push(format!(
                    "Неизвестно, когда создан том {name} или тот, что в выгрузке: сверить их \
                     нельзя."
                )),
            }
            // The volume itself tells whether anything wrote into it, also a container that
            // is gone, and in the engine's own clock. A plan does not download an image to
            // look: without one here, that is the reason.
            if export.no_image {
                images.push(format!(
                    "Нет образа Docker на этом Mac, чтобы заглянуть в том {name}: при новой \
                     выгрузке образ будет загружен."
                ));
                continue;
            }
            match (&part.fingerprint, export.prints.get(&volume.id)) {
                (Some(then), Some(Ok(now))) if then.changes.is_some() && then == now => {}
                (Some(then), Some(Ok(_))) if then.changes.is_some() => {
                    stale.push(format!("Том {name} изменился после выгрузки."))
                }
                (Some(_), Some(Ok(_))) | (None, _) => stale.push(format!(
                    "Выгрузка не записала, каким был том {name}: сравнить его с нынешним нельзя."
                )),
                (Some(_), Some(Err(why))) => {
                    stale.push(format!("Том {name} не удалось сравнить с выгрузкой. {why}"))
                }
                (Some(_), None) => stale.push(format!(
                    "Том {name} не удалось сравнить с выгрузкой: Docker его не показал."
                )),
            }
        }
        for reason in stale {
            self.block(reason, RESTING);
        }
        for reason in images {
            self.block(
                reason,
                "Выгрузите проект заново или загрузите образ: docker pull alpine:3",
            );
        }
    }
    /// The export, and what about it keeps it from standing in for the snapshot.
    pub(super) fn standin(&mut self, held: &Held, stamp: &str) {
        let manifest = held.manifest.as_ref().ok();
        let volumes = manifest.into_iter().flat_map(|manifest| {
            let volumes = manifest.snapshots.iter().skip(1);
            volumes.map(|part| part.name.clone())
        });
        self.export = Some(ExportFile {
            file: held.file.clone(),
            taken_at: manifest.map(|manifest| manifest.taken_at),
            volumes: volumes.collect(),
            excluded: manifest.map(|m| m.excluded.clone()).unwrap_or_default(),
            sha256: held.noted.as_ref().ok().cloned(),
            manifest: manifest.cloned(),
            prints: held.prints.clone(),
            no_image: held.no_image,
        });
        let other = "Выберите файл выгрузки этого проекта или другой способ сохранить его";
        match &held.manifest {
            Err(why) => self.block(why.clone(), other),
            Ok(manifest) if manifest.root != self.root => self.block(
                format!(
                    "Выгрузка {} сделана из другой папки: {}.",
                    shown(&held.file.display().to_string()),
                    shown(&manifest.root.display().to_string())
                ),
                other,
            ),
            Ok(manifest) => {
                let git = (&self.git.refs, &self.git.tree);
                if manifest.stamp != stamp || (&manifest.git.refs, &manifest.git.tree) != git {
                    self.block(CHANGED, AGAIN);
                } else if let Some(path) = &held.changed {
                    let path = self.inside(path);
                    let reason =
                        format!("Проект изменился после выгрузки: {path} изменён позже неё.");
                    self.block(reason, AGAIN);
                }
                for path in &held.missed {
                    let reason = format!(
                        "Выгрузка обошла {}, а сборка или установка её не вернёт.",
                        self.inside(path)
                    );
                    self.block(reason, "Выгрузите проект заново без этого исключения");
                }
            }
        }
        if let Err(why) = &held.noted {
            self.block(
                why.clone(),
                "Положите рядом с файлом выгрузки заметку, вышедшую с ним",
            );
        }
        if held.file.starts_with(&self.root) {
            self.block(
                "Файл выгрузки лежит внутри папки проекта и ушёл бы в Корзину вместе с ней.",
                "Перенесите файл и его заметку из папки проекта",
            );
        }
    }
}
