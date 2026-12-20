//! The survey as the board reads it: the project's rows in groups, each with whether it may be
//! cut and why not, what stays whatever is ticked, and two ready choices.
use super::{
    Git, Look,
    presets::Presets,
    rows::{More, Row, SHOWN, Section, measured, ranked, shares, take},
};
use crate::projects::{
    history::{Note, Store},
    records::{self, Mark},
};
use serde::Serialize;
use std::{io, path::PathBuf};

/// A list as the number of its items.
fn count<S: serde::Serializer>(list: &[PathBuf], to: S) -> Result<S::Ok, S::Error> {
    to.serialize_u64(list.len() as u64)
}

/// How many names of new work the survey lists.
const UNTRACKED: usize = 50;

#[derive(Serialize)]
pub(in crate::projects::trim) struct Group {
    pub id: Section,
    /// Where the space lies, not what the group's tick takes: what the group's rows hold, each
    /// byte once, a row inside another counted in its own group and not again in its parent's.
    /// The Git store's group has the store's size.
    pub bytes: Option<u64>,
    /// A row of the group has no size: `bytes` is what is known, at least.
    pub bytes_at_least: bool,
    pub rows: Vec<Row>,
    pub more: Option<More>,
    /// The Git store's group only.
    #[serde(flatten)]
    pub store: Option<Facts>,
}
/// What the Git store's group adds: the note of an earlier cut and the whole look, for the
/// board's line of facts. Both are `null` when Git could not be asked.
#[derive(Serialize)]
pub(in crate::projects::trim) struct Facts {
    pub cut: Option<Note>,
    pub store: Option<Store>,
}
#[derive(Serialize)]
pub(in crate::projects::trim) struct Stays {
    /// The folder's size without its rows.
    pub bytes: Option<u64>,
    /// New work Git does not track. It stays.
    pub untracked: Option<Vec<String>>,
    /// Settings and keys, relative to the root. They are never rows.
    pub settings: Option<Vec<String>>,
}
#[derive(Serialize)]
pub(super) struct Ready {
    pub configured: bool,
    pub reachable: bool,
    pub repo: Option<String>,
}

/// How many session logs a record would be given, and how large they are.
#[derive(Serialize)]
pub(super) struct Logs {
    pub count: usize,
    pub bytes: u64,
}

/// The project by groups.
#[derive(Serialize)]
pub struct Survey {
    pub(super) project: String,
    pub(in crate::projects::trim) root: PathBuf,
    pub(in crate::projects::trim) bytes: Option<u64>,
    /// Other projects of the inventory inside the folder: not looked into, and not counted in
    /// its size. The JSON says how many, and only when there are any.
    #[serde(serialize_with = "count", skip_serializing_if = "Vec::is_empty")]
    pub(super) nested: Vec<PathBuf>,
    pub(in crate::projects::trim) git: Git,
    pub(super) archive: Ready,
    pub(in crate::projects::trim) groups: Vec<Group>,
    pub(in crate::projects::trim) stays: Stays,
    pub(super) presets: Presets,
    /// The project's newest record whose file still exists.
    pub(super) record: Option<Mark>,
    /// The session logs a record of the project would be given now: how many, and their size.
    pub(super) logs: Logs,
    /// The owner's home folder, from which a place outside the project reads.
    #[serde(skip)]
    pub(super) home: PathBuf,
}
impl Look<'_> {
    /// The survey of this look while it is still measuring. The rows of the groups that show
    /// all of theirs are decided meanwhile; the other groups need the sizes to choose what they
    /// show.
    pub(in crate::projects::trim) fn survey(mut self) -> io::Result<Survey> {
        let count = |section| {
            self.rows
                .iter()
                .filter(|row| row.section == section)
                .count()
        };
        let whole: Vec<Section> = Section::ALL
            .into_iter()
            .filter(|s| count(*s) <= SHOWN)
            .collect();
        let early = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| whole.contains(&row.section));
        let early: Vec<usize> = early.map(|(at, _)| at).collect();
        self.judge(&early);
        self.sized()?;
        let mut groups = Vec::new();
        let mut shown = Vec::new();
        // Every byte counts once, in the group of the innermost row that holds it. The row
        // itself still shows its whole size.
        let own = shares(&self.rows);
        for section in Section::ALL {
            let rows = self.rows.iter().enumerate();
            let rows = rows.filter(|(_, row)| row.section == section);
            let at: Vec<usize> = rows.map(|(at, _)| at).collect();
            if at.is_empty() {
                continue;
            }
            let (mut bytes, mut at_least) = measured(at.iter().map(|at| own[*at]));
            // Both rows of the store act on the same bytes.
            let mut store = None;
            if section == Section::History {
                let seen = self.store.take().map(Result::ok);
                let seen = seen.flatten();
                (bytes, at_least) = (seen.as_ref().and_then(|store| store.bytes), false);
                store = Some(Facts {
                    cut: seen.as_ref().and_then(|store| store.cut.clone()),
                    store: seen,
                });
            }
            // The store's two rows have no size to rank by: the pack, then the cut.
            let (at, more) = match section {
                Section::History => (at, None),
                _ => ranked(&self.rows, at),
            };
            shown.push(at);
            groups.push((section, (bytes, at_least), more, store));
        }
        self.judge(&shown.concat());
        let presets = self.presets(&shown.concat());
        // Settings found inside the rows join those Git or the folder listed.
        let mut settings = self.settings.take();
        for found in std::mem::take(&mut self.found) {
            let listed = settings.get_or_insert_with(Vec::new);
            if !listed.contains(&found) {
                listed.push(found);
            }
        }
        let stays = Stays {
            bytes: self.rest(),
            untracked: self
                .untracked
                .take()
                .map(|names| names.into_iter().take(UNTRACKED).collect()),
            settings,
        };
        let mut rows: Vec<Option<Row>> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(Some)
            .collect();
        let groups = groups.into_iter().zip(&shown);
        let groups = groups.map(|((id, (bytes, bytes_at_least), more, store), at)| Group {
            id,
            bytes,
            bytes_at_least,
            rows: take(&mut rows, at),
            more,
            store,
        });
        Ok(Survey {
            groups: groups.collect(),
            stays,
            presets,
            record: records::last(self.request.config, self.request.home, &self.root),
            logs: Logs {
                count: self.logs.len(),
                bytes: self.logs.iter().map(|(_, bytes)| bytes).sum(),
            },
            home: self.request.home.to_path_buf(),
            project: self.name(),
            bytes: self.bytes,
            archive: Ready {
                configured: self.archive.configured,
                reachable: self.archive.reachable,
                repo: self.archive.repo.clone(),
            },
            git: self.git,
            nested: self.nested,
            root: self.root,
        })
    }
}
