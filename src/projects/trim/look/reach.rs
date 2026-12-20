//! Rows the first look did not list: leftovers outside the folder, looked for once an id needs
//! them, and the children of a folder the owner unfolds.
use super::{
    Look, local,
    rows::{How, More, Row, Section, State, ranked, take},
};
use crate::{
    owner,
    projects::{sheet::Place, tails},
};
use serde::Serialize;
use std::{io, path::PathBuf};

/// The brief names a row by this many first characters of its id.
pub(crate) const SHORT: usize = 8;

/// An id as the survey prints it: at least eight of the characters 0–9 and a–f. What else
/// was typed is told as it is, never as a survey out of date.
pub(crate) fn well_formed(id: &str) -> io::Result<()> {
    let shown: String = id.chars().filter(|c| !c.is_control()).take(16).collect();
    let fault = if id.chars().any(|c| c.is_ascii_uppercase()) {
        "пишется строчными буквами"
    } else if !id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        "состоит из цифр и букв a–f"
    } else if id.len() < SHORT {
        "не короче 8 знаков"
    } else {
        return Ok(());
    };
    Err(io::Error::other(format!(
        "Id строки {fault}, как его печатает survey, а назван «{shown}»."
    )))
}

/// The id among `ids` that is `id`, or else the only one that begins with it, when it is at
/// least as long as the brief prints it. Two ids that begin so are an error: the plan must
/// never guess which row was meant.
pub(crate) fn matching<'a>(
    ids: impl Iterator<Item = &'a str> + Clone,
    id: &str,
) -> io::Result<Option<&'a str>> {
    if let Some(exact) = ids.clone().find(|known| *known == id) {
        return Ok(Some(exact));
    }
    if id.chars().count() < SHORT {
        return Ok(None);
    }
    let mut begun = ids.filter(|known| known.starts_with(id));
    match (begun.next(), begun.next()) {
        (Some(_), Some(_)) => Err(io::Error::other(format!(
            "Строк, чей id начинается с {}, несколько: укажите id длиннее.",
            id.chars().take(16).collect::<String>()
        ))),
        (one, _) => Ok(one),
    }
}

impl Look<'_> {
    /// Leftovers outside the folder named after the project. One found only by a plain word
    /// may be somebody else's, so it is locked.
    pub(super) fn leftovers(&mut self) {
        let identifiers = tails::identifiers(&self.root);
        for hit in tails::search(self.request.home, &identifiers) {
            if hit.path.starts_with(&self.root) {
                continue;
            }
            let shown = hit
                .path
                .strip_prefix(self.request.home)
                .unwrap_or(&hit.path);
            let lock = owner::plain_word(&hit.matched);
            let plain = lock.is_some();
            let how = How::Owner { lock };
            let title = shown.display().to_string();
            let mut row = Row::new(
                Section::Tails,
                title,
                "leftover",
                Place::Path(hit.path),
                how,
            );
            row.bytes = (!hit.partial).then_some(hit.bytes);
            row.changed_at = hit.modified;
            row.plain = plain;
            self.rows.push(row);
        }
        self.tails = true;
        self.settle();
    }

    /// The row with this id, or with the only id that begins with it. A leftover is looked
    /// for if it was not yet.
    pub(super) fn find(&mut self, id: &str) -> io::Result<usize> {
        well_formed(id)?;
        let at = |rows: &[Row]| {
            let found = matching(rows.iter().map(|row| row.id.as_str()), id)?;
            Ok::<_, io::Error>(found.and_then(|found| rows.iter().position(|r| r.id == found)))
        };
        if let Some(found) = at(&self.rows)? {
            return Ok(found);
        }
        if !self.tails {
            self.leftovers();
        }
        if let Some(found) = at(&self.rows)? {
            return Ok(found);
        }
        // The dialog's brief names findings of the inventory by ids of the same look.
        if matching(self.snapshot.ids(), id).ok().flatten().is_some() {
            return Err(io::Error::other(
                "Это id находки из сводки диалога, а здесь нужен id строки доски из survey.",
            ));
        }
        Err(io::Error::other(format!(
            "Разбор устарел: строки {} в нём больше нет. Обновите разбор.",
            id.chars().take(12).collect::<String>()
        )))
    }
    /// The whole ids of these rows, each named by its id or by the beginning of it.
    pub(in crate::projects::trim) fn whole(&mut self, ids: &[String]) -> io::Result<Vec<String>> {
        let mut whole = Vec::with_capacity(ids.len());
        for id in ids {
            let at = self.find(id)?;
            whole.push(self.rows[at].id.clone());
        }
        Ok(whole)
    }
    /// Unfolds the folder rows `inside` names, in turn, parents before children: their whole
    /// ids.
    pub(in crate::projects::trim) fn open(&mut self, inside: &[String]) -> io::Result<Vec<String>> {
        let mut whole = Vec::with_capacity(inside.len());
        for id in inside {
            let at = self.find(id)?;
            let id = self.rows[at].id.clone();
            self.unfold(&id)?;
            whole.push(id);
        }
        Ok(whole)
    }
    /// The rows these ids name, by whole id and with their state, once the folder rows `inside`
    /// names were unfolded in turn.
    pub(in crate::projects::trim) fn named(
        &mut self,
        inside: &[String],
        ids: &[String],
    ) -> io::Result<Vec<(String, &'static str)>> {
        self.open(inside)?;
        let mut at = Vec::with_capacity(ids.len());
        for id in ids {
            at.push(self.find(id)?);
        }
        self.judge(&at);
        let named = at.iter().map(|at| &self.rows[*at]);
        Ok(named
            .map(|row| (row.id.clone(), row.state.name()))
            .collect())
    }
    /// The ids of every row of the look.
    pub(in crate::projects::trim) fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.id.clone()).collect()
    }
    /// Unfolds a folder row: its direct children become rows of its group, decided by the
    /// owner's checks, and they keep the trim's own lock of the folder (the only copy of the
    /// source, a leftover found only by its name). A held folder does not unfold. A child that
    /// is a row already stays the row it is. The answer is the children and whether the
    /// folder holds more than its listing reached.
    pub(in crate::projects::trim) fn unfold(&mut self, id: &str) -> io::Result<(Vec<usize>, bool)> {
        let at = self.find(id)?;
        self.judge(&[at]);
        let row = &self.rows[at];
        let refused = |why: &str| {
            let title = &row.title;
            io::Error::other(format!("Строку «{title}» нельзя раскрыть: {why}"))
        };
        if row.state == State::Held {
            let why = row
                .reason
                .as_deref()
                .unwrap_or("Движок не отпускает объект.");
            return Err(refused(why));
        }
        let folder = row.path.clone().filter(|path| path.is_dir());
        let (Some(folder), How::Owner { lock }) = (folder, &row.how) else {
            return Err(refused("это не папка проекта."));
        };
        let (section, step, rebuilt, plain) = (row.section, row.step, row.rebuilt, row.plain);
        let lock = lock.clone();
        let listing = self
            .watch
            .contents_except(&folder, &self.nested)
            .map_err(|e| refused(&e.to_string()))?;
        let mut children = Vec::new();
        for entry in listing.entries {
            if let Some(known) = self
                .rows
                .iter()
                .position(|row| row.path.as_ref() == Some(&entry.path))
            {
                children.push(known);
                continue;
            }
            if local::setting(&entry.path) {
                continue;
            }
            let title = self.shown(&entry.path);
            let how = How::Owner { lock: lock.clone() };
            let mut child = Row::new(section, title, "entry", Place::Path(entry.path), how);
            child.bytes = (!entry.partial).then_some(entry.bytes);
            child.changed_at = entry.modified;
            child.decided = Some(entry.decision);
            (child.step, child.rebuilt, child.plain) = (step, rebuilt, plain);
            children.push(self.rows.len());
            self.rows.push(child);
        }
        self.settle();
        Ok((children, listing.limited))
    }
}

/// The children of an unfolded folder row.
#[derive(Serialize)]
pub struct Unfolded {
    pub(super) rows: Vec<Row>,
    pub(super) more: Option<More>,
    /// Where the places of the rows read from.
    #[serde(skip)]
    pub(super) root: PathBuf,
    #[serde(skip)]
    pub(super) home: PathBuf,
}
impl Look<'_> {
    /// The children of the folder this look unfolded last. `limited`: the folder holds more
    /// than its listing reached, so what is left over has no known size.
    pub(in crate::projects::trim) fn unfolded(
        mut self,
        children: Vec<usize>,
        limited: bool,
    ) -> Unfolded {
        let (at, mut more) = ranked(&self.rows, children);
        if limited {
            let count = more.as_ref().map_or(0, |more| more.count);
            more = Some(More { count, bytes: None });
        }
        self.judge(&at);
        let mut rows: Vec<Option<Row>> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(Some)
            .collect();
        Unfolded {
            rows: take(&mut rows, &at),
            more,
            home: self.request.home.to_path_buf(),
            root: self.root,
        }
    }
}
