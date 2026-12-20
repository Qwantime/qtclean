//! Linked checkouts in the look: Git's own list of them as it is now, also of those made after
//! the scan, and the owner's limits on a checkout that would go to the Trash.
use super::{
    Look, local,
    rows::{How, Row, Section},
};
use crate::{disk, host::each, projects::sheet::Place, worktrees::Sorted};
use std::io;

impl Look<'_> {
    /// Every linked checkout of the folder's own repository, inside the folder or not.
    /// `sorted` is Git's answer, `None` for a folder that is not a repository of its own. The
    /// checkouts are searched side by side.
    pub(super) fn checkouts(&mut self, sorted: Option<io::Result<Vec<Sorted>>>) -> io::Result<()> {
        let Some(sorted) = sorted else {
            return Ok(());
        };
        let sorted = sorted
            .map_err(|e| io::Error::other(format!("Git не перечислил рабочие копии: {e}")))?;
        let kept = each(&sorted, |checkout| self.kept(checkout));
        for (checkout, kept) in sorted.into_iter().zip(kept) {
            let path = checkout.linked.path.clone();
            self.checkouts.push(path.clone());
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let title = format!("Worktree · {name}");
            let how = match kept {
                Some(reason) => How::Held(reason),
                None => How::Checkout(Box::new(checkout)),
            };
            let row = Row::new(
                Section::Worktrees,
                title,
                "worktree",
                Place::Path(path),
                how,
            );
            self.rows.push(row);
        }
        Ok(())
    }
    /// Why a checkout stays whatever its state: the owner's limits hold for it as for any
    /// folder that goes to the Trash.
    fn kept(&self, checkout: &Sorted) -> Option<String> {
        let path = checkout.linked.path.as_path();
        if disk::preserved(path) {
            return Some(
                "Рабочая копия лежит в папке с защищённым именем: движок её не убирает, как и \
                 при удалении проекта целиком."
                    .into(),
            );
        }
        if let Some(project) = self.snapshot.project_below(path) {
            let project = project.strip_prefix(path).unwrap_or(project);
            return Some(format!(
                "Внутри рабочей копии проект {}: уберите его отдельно.",
                project.display()
            ));
        }
        // Only a checkout with work of its own goes to the Trash; a clean one holds nothing
        // that Git does not track. It is searched to its last level, for repositories, without
        // entering what Git ignores in it: build folders and installs.
        checkout.discard.as_ref()?;
        let listing = checkout.listing.as_deref().unwrap_or_default();
        let ignored = local::parse(listing, path, b"").ignored;
        let found = local::search(path, self.budget, &ignored);
        let mut nested = found.repositories.iter().filter(|repo| *repo != path);
        if let Some(repo) = nested.next() {
            return Some(format!(
                "Внутри рабочей копии репозиторий Git {}: его коммиты ушли бы в Корзину вместе \
                 с ней.",
                repo.strip_prefix(path).unwrap_or(repo).display()
            ));
        }
        found.cut_short.then(|| {
            "Копия слишком велика, чтобы проверить, нет ли внутри других репозиториев.".into()
        })
    }
}
