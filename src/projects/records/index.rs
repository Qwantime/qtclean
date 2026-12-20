//! `records.json` in the app's folder: a note of every record QtClean had QtArchitect write,
//! by which the survey knows a project's record and the app lists them. A lock file beside it
//! is held while it is read, changed and written, so two runs that end together lose nothing.
//! A file that is not a list of notes as this build writes them is never lost: what it holds
//! that fits is kept, and it is set aside before anything is written over it.

use super::{
    look::{WAIT, present},
    settings::save,
};
use crate::model::now;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const FILE: &str = "records.json";
/// More than enough for every note of a long life of records.
const LARGEST: u64 = 16 * 1024 * 1024;

/// One record written: whose it is, where it lies, when it was made, and what QtArchitect said
/// of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Note {
    /// The project's id in the inventory and its folder.
    pub project: String,
    pub root: PathBuf,
    pub file: PathBuf,
    /// When the run began, in seconds since 1970.
    pub at: u64,
    pub title: String,
    pub state: Option<String>,
    pub cards: Option<u64>,
    pub kept: Option<u64>,
    pub dropped: Option<u64>,
    pub partial: bool,
    pub model: Option<String>,
    pub cost_usd: Option<f64>,
}
impl Note {
    /// The note of QtArchitect's result for a record of the project at `root`.
    pub(super) fn of(result: &Value, project: &str, root: &Path, file: &Path, at: u64) -> Self {
        let text = |key: &str| result[key].as_str().map(str::to_owned);
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        Self {
            project: project.into(),
            root: root.into(),
            file: file.into(),
            at,
            title: text("title").unwrap_or_else(|| stem.into_owned()),
            state: text("state"),
            cards: result["cards"].as_u64(),
            kept: result["kept"].as_u64(),
            dropped: result["dropped"].as_u64(),
            partial: result["partial"].as_bool().unwrap_or(false),
            model: text("model"),
            cost_usd: result["usage"]["cost_usd"].as_f64(),
        }
    }
}

/// Held while `records.json` is read, changed and written. The system lets go of it when its
/// holder ends, however it ends.
pub(super) struct Lock(fs::File);
pub(super) fn lock(config: &Path) -> io::Result<Lock> {
    fs::create_dir_all(config)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(config.join("records.lock"))?;
    file.lock()?;
    Ok(Lock(file))
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// What reading `records.json` found wrong with it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Damage {
    None,
    /// So many of its notes did not fit and were left out.
    Dropped(usize),
    /// It is not a list of notes at all.
    Foreign,
}
impl Damage {
    /// What the owner is told of it: with `aside`, the name the old file was set aside under
    /// before a new one was written.
    pub(super) fn said(&self, aside: Option<&str>) -> Option<String> {
        Some(match (self, aside) {
            (Self::None, _) => return None,
            (Self::Dropped(count), Some(aside)) => format!(
                "В records.json не прочитано записей: {count}; они отброшены, прежний файл \
                 сохранён как {aside}."
            ),
            (Self::Dropped(count), None) => {
                format!("В records.json не прочитано записей: {count}; они не учтены.")
            }
            (Self::Foreign, Some(aside)) => format!(
                "Файл records.json не был списком записок; он сохранён как {aside}, список \
                 начат заново."
            ),
            (Self::Foreign, None) => {
                "Файл records.json не похож на список записок; записки из него не учтены.".into()
            }
        })
    }
}

/// A note as it is listed: present, or with a disk that did not answer.
pub(super) struct Listed<'a> {
    pub note: &'a Note,
    pub unknown: bool,
}
/// The project's newest record, as far as its disk answers.
pub(super) enum Last<'a> {
    None,
    Present(&'a Note),
    /// The newest of the project's notes whose file could not be looked at.
    Unknown(&'a Note),
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Index {
    notes: Vec<Note>,
}
impl Index {
    /// Reads the index and what is wrong with it. A file that is not a regular file, or is
    /// larger than an index grows, is refused and left as it is.
    pub(super) fn read(config: &Path) -> io::Result<(Self, Damage)> {
        let file = config.join(FILE);
        let Ok(meta) = fs::symlink_metadata(&file) else {
            return Ok((Self::default(), Damage::None));
        };
        if !meta.is_file() || meta.len() > LARGEST {
            return Err(io::Error::other(
                "Файл records.json — не обычный файл или больше 16 МБ: QtClean его не трогает. \
                 Разберите его вручную.",
            ));
        }
        let Ok(raw) = serde_json::from_slice::<Value>(&fs::read(&file)?) else {
            return Ok((Self::default(), Damage::Foreign));
        };
        let Some(listed) = raw.get("notes").and_then(Value::as_array) else {
            return Ok((Self::default(), Damage::Foreign));
        };
        let notes = listed
            .iter()
            .map(|note| serde_json::from_value(note.clone()));
        let notes: Vec<Note> = notes.filter_map(Result::ok).collect();
        let damage = match listed.len() - notes.len() {
            0 => Damage::None,
            count => Damage::Dropped(count),
        };
        Ok((Self { notes }, damage))
    }
    /// The index as far as it can be read; one that cannot knows nothing.
    pub(super) fn load(config: &Path) -> Self {
        Self::read(config)
            .map(|(index, _)| index)
            .unwrap_or_default()
    }
    /// Writes the index under the lock. A file it was read from with damage is set aside first
    /// under a dated name, which is given back.
    pub(super) fn save(
        &self,
        config: &Path,
        _lock: &Lock,
        damage: &Damage,
    ) -> io::Result<Option<String>> {
        let mut aside = None;
        if *damage != Damage::None {
            let at = now();
            let name = format!("records.damaged-{}-{at}.json", day(at));
            fs::rename(config.join(FILE), config.join(&name))?;
            aside = Some(name);
        }
        save(config, FILE, &serde_json::to_vec_pretty(self)?)?;
        Ok(aside)
    }
    /// The note of this file, if there is one.
    pub(super) fn noted(&self, file: &Path) -> Option<&Note> {
        self.notes.iter().find(|note| note.file == file)
    }
    /// Notes a record. A note of the same file before it gives way.
    pub(super) fn note(&mut self, note: Note) {
        self.notes.retain(|kept| kept.file != note.file);
        self.notes.push(note);
    }
    /// The notes, newest first; of two begun in the same second, the one noted later.
    fn newest(&self) -> Vec<&Note> {
        let mut notes: Vec<&Note> = self.notes.iter().rev().collect();
        notes.sort_by_key(|note| std::cmp::Reverse(note.at));
        notes
    }
    /// The notes whose files still lie where they were written, newest first, and those whose
    /// disk did not answer. Once a folder's disk did not answer, its other files are not asked.
    pub(super) fn listed(&self) -> Vec<Listed<'_>> {
        let mut silent: Vec<&Path> = vec![];
        let mut listed = vec![];
        for note in self.newest() {
            let folder = note.file.parent().unwrap_or(Path::new(""));
            let found = match silent.contains(&folder) {
                true => None,
                false => present(&note.file, WAIT),
            };
            match found {
                Some(true) => listed.push(Listed {
                    note,
                    unknown: false,
                }),
                Some(false) => {}
                None => {
                    silent.push(folder);
                    listed.push(Listed {
                        note,
                        unknown: true,
                    });
                }
            }
        }
        listed
    }
    /// The newest record of the project at `root` that still lies where it was written and is
    /// in its place by `shelf`. Only the project's notes are looked at, newest first, so
    /// commonly one file is asked about.
    pub(super) fn last(&self, root: &Path, shelf: &dyn Fn(&Path) -> bool) -> Last<'_> {
        let ours = self.newest().into_iter().filter(|note| note.root == root);
        for note in ours {
            match present(&note.file, WAIT) {
                Some(true) if shelf(&note.file) => return Last::Present(note),
                Some(_) => continue,
                None => return Last::Unknown(note),
            }
        }
        Last::None
    }
}

/// The file is a record in its place: a regular `.md` file inside the records folder, by its
/// real path. Nothing else is listed for the owner to open, nor noted.
pub(super) fn shelved(file: &Path, records: &Path) -> bool {
    let (Ok(real), Ok(records)) = (file.canonicalize(), records.canonicalize()) else {
        return false;
    };
    let markdown = real.extension() == Some("md".as_ref());
    real.starts_with(&records) && markdown && fs::metadata(&real).is_ok_and(|m| m.is_file())
}

/// The owner's calendar day of a moment, as `YYYY-MM-DD`.
pub(crate) fn day(at: u64) -> String {
    #[cfg(unix)]
    {
        let time = at as libc::time_t;
        // SAFETY: an all-zero `tm` is a valid value, and `localtime_r` writes only into it.
        let mut local: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&time, &mut local) }.is_null() {
            let (year, month) = (local.tm_year + 1900, local.tm_mon + 1);
            return format!("{year:04}-{month:02}-{:02}", local.tm_mday);
        }
    }
    let utc = chrono::DateTime::from_timestamp(at as i64, 0).unwrap_or_default();
    utc.date_naive().to_string()
}

#[cfg(all(test, unix))]
mod tests;
