//! The snapshot a plan may begin with: the project folder saved into the archive and proven
//! before anything goes, without what an install or a build brings back.
use super::{Act, Plan, Step};
use crate::{
    disk, owner,
    projects::{
        sheet::{Excluded, Kind, Place},
        trim::look::{Look, rows::Section},
    },
};
use std::path::Path;

impl Plan {
    /// The snapshot comes first, and what stands in its way blocks the plan. `restorable` is
    /// what it leaves out.
    pub(super) fn snapshot(&mut self, restorable: Vec<Excluded>) {
        let archive = &self.archive;
        let inside = archive
            .repo
            .as_deref()
            .and_then(|repo| Path::new(repo).canonicalize().ok());
        if !archive.configured {
            self.block(
                "Архив не настроен: снимок проекта некуда сохранить.",
                "Настройте хранилище архива в QtClean",
            );
        } else if !archive.reachable {
            let problem = archive.problem.as_deref().unwrap_or_default();
            self.block(
                format!("Архив недоступен. {problem}"),
                "Подключите диск с хранилищем или настройте архив заново",
            );
        } else if inside.is_some_and(|repo| repo.starts_with(&self.root)) {
            self.block(
                "Хранилище архива лежит внутри папки проекта: снимок попал бы сам в себя.",
                "Перенесите хранилище в другое место",
            );
        }
        self.archive.excluded = restorable;
        self.archive.excluded.sort_by(|a, b| a.path.cmp(&b.path));
        let mut effect = "Папка проекта сохраняется в архив. До первого удаления снимок \
                          читается обратно и сверяется."
            .to_owned();
        if !self.archive.excluded.is_empty() {
            effect += &format!(
                " В снимок не входят папки, которые вернёт установка или сборка: {}.",
                self.archive.excluded.len()
            );
        }
        let repo = self.archive.repo.clone().unwrap_or_default();
        let step = Step::new(Kind::Snapshot, Place::Path(repo.into()), None, &effect);
        self.steps.push(step);
        self.acts.push(Act::Snapshot);
    }
}

impl Look<'_> {
    /// What a build or an install restores stays out of the snapshot, as in a removal of the
    /// whole project. A tracked folder may hold uncommitted changes, so it goes in.
    pub(super) fn restorable(&self) -> Vec<Excluded> {
        let restorable = self.rows.iter().filter(|row| {
            matches!(row.section, Section::Rebuild | Section::Agents)
                && row.rebuilt
                && row.path.as_deref().is_some_and(|path| {
                    path != self.root
                        && path.starts_with(&self.root)
                        && !disk::preserved(path)
                        && disk::physical(path)
                        && path.is_dir()
                        && owner::tracked(path).is_ok_and(|tracked| !tracked)
                })
        });
        let excluded = restorable.filter_map(|row| {
            Some(Excluded {
                path: row.path.clone()?,
                bytes: row.bytes,
                partial: false,
            })
        });
        excluded.collect()
    }
}
