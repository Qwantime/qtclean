//! Where a record goes: the project's name and the day, `-2`, `-3`… for another project of the
//! same name, reserved the moment it is chosen, and a draft beside it that QtArchitect writes.
//! What a run leaves behind is taken back: its draft and its empty reservation however the run
//! ends, and by the next run what a run that died left.

use super::{
    index::Index,
    run::{GRACE, LIMIT},
};
use crate::projects::prompt::plain;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A day holds at most this many records of projects of one name.
const SAME_NAME: usize = 999;
/// A record's file name keeps at most this many bytes of the project's name.
const NAME: usize = 200;

/// Where one record goes. However the run ends, a panic included, what it reserved and drafted
/// is let go unless the record was kept.
pub(super) struct Place {
    pub file: PathBuf,
    pub draft: PathBuf,
    reserved: bool,
    kept: bool,
}
impl Place {
    /// The record took its name: nothing is let go.
    pub(super) fn keep(&mut self) {
        self.kept = true;
    }
}
impl Drop for Place {
    /// Lets go of the draft, and of the name the run reserved while that is still empty.
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let _ = fs::remove_file(&self.draft);
        if self.reserved && fs::symlink_metadata(&self.file).is_ok_and(|meta| meta.len() == 0) {
            let _ = fs::remove_file(&self.file);
        }
    }
}

/// The part of a record's file name taken from the project's folder: one line, without dots
/// and dashes in front, at most 200 bytes cut between characters, or `project`.
pub(super) fn stem(root: &Path) -> String {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let name = plain(&name, usize::MAX);
    let mut stem = String::new();
    for c in name.trim_start_matches(['.', '-']).chars() {
        if stem.len() + c.len_utf8() > NAME {
            break;
        }
        stem.push(c);
    }
    match stem.trim().is_empty() {
        true => "project".into(),
        false => stem,
    }
}

/// A process with this id runs: a signal 0 finds it.
fn alive(pid: i32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only asks whether the process exists.
        let found = unsafe { libc::kill(pid, 0) } == 0;
        found || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}
/// Removes the drafts in `folder` whose writer is gone: `.NAME.writing-PID.md` of a process
/// that no longer runs.
fn sweep(folder: &Path) {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let pid = name
            .strip_prefix('.')
            .and_then(|name| name.strip_suffix(".md"));
        let pid = pid.and_then(|name| name.rsplit_once(".writing-"));
        let pid = pid.and_then(|(_, pid)| pid.parse::<i32>().ok());
        if pid.is_some_and(|pid| pid > 0 && !alive(pid)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
/// A name reserved by a run that died: empty, noted for nobody, and older than a run lasts.
fn abandoned(file: &Path, index: &Index) -> bool {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return false;
    };
    let age = meta.modified().ok().and_then(|at| at.elapsed().ok());
    meta.is_file()
        && meta.len() == 0
        && index.noted(file).is_none()
        && age.is_some_and(|age| age > LIMIT + GRACE)
}

/// Where a record of the project at `root` made on `day` goes in `folder`, chosen under the
/// index's lock. The day's record of the same project, while its file is there, is replaced
/// once the new one is written. A file that is another project's record, or that QtClean never
/// noted, is left as it is, and the name takes `-2`, `-3`…; a name a run that died reserved is
/// taken back.
pub(super) fn place(index: &Index, folder: &Path, root: &Path, day: &str) -> io::Result<Place> {
    sweep(folder);
    let stem = stem(root);
    for count in 1..=SAME_NAME {
        let name = match count {
            1 => format!("{stem}-{day}"),
            n => format!("{stem}-{day}-{n}"),
        };
        let file = folder.join(format!("{name}.md"));
        let draft = folder.join(format!(".{name}.writing-{}.md", std::process::id()));
        let place = |reserved| Place {
            file: file.clone(),
            draft: draft.clone(),
            reserved,
            kept: false,
        };
        let ours = index.noted(&file).is_some_and(|note| note.root == root);
        if ours && fs::symlink_metadata(&file).is_ok() {
            return Ok(place(false));
        }
        let mut create = fs::OpenOptions::new();
        match create.write(true).create_new(true).open(&file) {
            Ok(_) => return Ok(place(true)),
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) if abandoned(&file, index) => {
                // Taken back: from now on it is this run's, and young again.
                fs::File::options()
                    .write(true)
                    .open(&file)?
                    .set_modified(SystemTime::now())?;
                return Ok(place(true));
            }
            Err(_) => {}
        }
    }
    Err(io::Error::other(format!(
        "За {day} в папке записок уже {SAME_NAME} записок проектов «{stem}»."
    )))
}

#[cfg(all(test, unix))]
mod tests;
