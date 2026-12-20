//! The `history` group: the Git store of a repository of its own, packed without losing
//! anything, or cut down to the last snapshot of its branches. The survey and a plan that does
//! not cut the history take the quick look of the `history` module, which asks neither the
//! server nor the archive; a plan that cuts it takes the full one.
use super::{
    Look,
    rows::{How, Row, Section},
};
use crate::projects::{
    history::{self, Depth, Prospect, Store},
    sheet::Place,
};
use std::path::{Path, PathBuf};

pub(in crate::projects::trim) const COMPACT: &str = "git-compact";
pub(in crate::projects::trim) const SHALLOW: &str = "git-shallow";

/// What the look of the store answered: the store, or why Git could not be asked.
pub(super) type Seen = Result<Store, String>;

/// The store as the `history` module sees it now, or `None` for a folder that is not a
/// repository of its own.
pub(super) fn seen(root: &Path, config: &Path, depth: Depth, others: &[PathBuf]) -> Option<Seen> {
    match history::look(root, config, depth, others) {
        Ok(store) => store.map(Ok),
        Err(failure) => Some(Err(failure.to_string())),
    }
}

/// One sentence for the owner: what stands in the way, then what lifts it.
fn sentence(reason: &str, lift: &str) -> String {
    let mut lift = lift.chars();
    let first = lift.next().into_iter().flat_map(char::to_lowercase);
    let lift: String = first.chain(lift).collect();
    format!("{reason}: {lift}.")
}

/// The Git directory that holds the store: `.git`, or the folder itself for a bare one.
fn directory(root: &Path) -> PathBuf {
    let dot = root.join(".git");
    let bare = !dot.exists() && root.join("HEAD").is_file() && root.join("objects").is_dir();
    if bare { root.to_path_buf() } else { dot }
}

impl Look<'_> {
    /// The rows of the `history` group for the store as `seen` describes it. Packing goes
    /// unless something holds the store. Cutting the history is always the owner's own word
    /// on that row: it is locked with the way the history would stay, or held with what stands
    /// in the way and what lifts it. A store whose history is already cut has no such row.
    pub(super) fn history(&mut self, seen: Option<Seen>) {
        let Some(seen) = seen else {
            return;
        };
        let place = || Place::Path(directory(&self.root));
        let held = match &seen {
            Ok(store) => store.held.clone(),
            Err(failure) => Some(failure.clone()),
        };
        let how = match held {
            Some(reason) => How::Held(reason),
            None => How::Store {
                lock: None,
                way: None,
            },
        };
        // Neither row has a size: what a pack or a cut frees is known once it is done, and the
        // store's size is the group's.
        let title = "Сжать историю без потерь".to_owned();
        let compact = Row::new(Section::History, title, COMPACT, place(), how);
        self.rows.push(compact);
        if let Ok(store) = &seen
            && store.shallow != Some(true)
        {
            let how = match &store.can_shallow {
                Prospect::Allowed { way, note } => How::Store {
                    lock: Some(note.clone()),
                    way: Some(*way),
                },
                Prospect::Refused { refused, lift } => How::Held(sentence(refused, lift)),
            };
            let title = "Оставить последний снимок".to_owned();
            self.rows
                .push(Row::new(Section::History, title, SHALLOW, place(), how));
        }
        self.store = Some(seen);
    }

    /// Looks at the store again the way the cut itself does, with the server or the archive
    /// asked, and puts its rows in place of those of the quick look. Their ids stay.
    pub(in crate::projects::trim) fn deepen(&mut self) {
        let seen = seen(&self.root, self.request.config, Depth::Full, &self.others);
        self.rows.retain(|row| row.section != Section::History);
        self.history(seen);
        self.settle();
    }

    /// Whether these ids name the row that cuts the history.
    pub(in crate::projects::trim) fn cuts_history(&self, ids: &[String]) -> bool {
        let rows = self.rows.iter();
        rows.filter(|row| row.section == Section::History)
            .find(|row| row.kind == SHALLOW)
            .is_some_and(|row| ids.contains(&row.id))
    }
}

/// What a history step does, in the owner's words. `note` is where the history would stay.
pub(in crate::projects::trim) fn effect(kind: &str, note: Option<&str>) -> String {
    match kind {
        SHALLOW => format!(
            "Оставить в истории Git только последний снимок веток и тегов: файлы и номера \
             коммитов не меняются, но git log покажет один коммит. {} Строка под замком, это \
             подтверждение снимает замок.",
            note.unwrap_or_default()
        ),
        _ => "Упаковать хранилище Git без потерь: остаётся всё, до чего доходят ветки, теги и \
              stash; уходит то, что отброшено (amend, reset) больше недели назад."
            .into(),
    }
}
