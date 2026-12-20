//! Packs a project into one file under a password the owner types, with a note beside it.
//!
//! The project folder and its Docker volumes are saved, as a backup saves them, into a new
//! restic repository in a hidden work folder inside the destination, and proven there. The
//! repository is then packed into `<project>-<date>.qtclean.tar`, read back and noted. The
//! password reaches restic on its input and is written nowhere. Whichever way the run ends,
//! the work folder goes, and a run that did not finish leaves the destination as it was. A
//! work folder that a killed run of this computer could not remove goes with the next export
//! into the same folder, once its process is gone.

use super::{
    Content, Digests, FORMAT, Manifest, Part,
    note::{Note, local},
    packing::{self, Meter},
    work::{Work, claim, fits, tidy},
};
use crate::{
    cleanup::metadata_stamp,
    projects::vault::{
        backup::{self, Backup},
        keychain::SHORTEST,
        process::{Watch, halted},
        restic::Restic,
        settings::Settings,
        upkeep,
    },
    worktrees::git,
};
use serde::Serialize;
use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use walkdir::WalkDir;

/// A password longer than this is not typed by hand.
const LONGEST: usize = 1024;
/// What a tar adds to the files it holds, beyond a header per entry.
const SLACK: u64 = 1 << 20;
/// How many exports of one project a folder takes on one day.
const SAME_DAY: u32 = 999;

/// What to export and where to.
pub struct Export<'a> {
    pub project: &'a Path,
    /// A folder outside the project. The file and its note go there.
    pub to: &'a Path,
    /// Paths inside the project to leave out: full, or relative to the project folder.
    pub excludes: &'a [PathBuf],
    pub volumes: &'a [String],
    /// The owner's note on the snapshots and in the note beside the file.
    pub label: Option<&'a str>,
}
#[derive(Serialize)]
pub struct Exported {
    file: PathBuf,
    note: PathBuf,
    /// The size of the file.
    bytes: u64,
    /// What was saved, before deduplication and compression.
    saved: u64,
    sha256: String,
    snapshots: Vec<Part>,
    /// The metadata stamp of the project folder when the export began.
    stamp: String,
    took_seconds: f64,
    /// A volume that was in use while it was read, a work folder that did not go.
    warnings: Vec<String>,
}

/// The first line of the input. It is as long as the archive asks its own password to be,
/// and it reads the same whoever types it again: one line without spaces at its ends.
fn password(input: &mut dyn BufRead) -> io::Result<String> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let password = line.trim_end_matches(['\n', '\r']);
    let length = password.chars().count();
    if length < SHORTEST {
        return Err(io::Error::other(format!(
            "Пароль выгрузки должен быть не короче {SHORTEST} символов."
        )));
    }
    if length > LONGEST || password != password.trim() || password.chars().any(char::is_control) {
        return Err(io::Error::other(format!(
            "Пароль выгрузки пишется в одну строку, без пробелов по краям и не длиннее \
             {LONGEST} символов."
        )));
    }
    Ok(password.into())
}

/// The files of the project folder outside the excluded paths, by size.
fn measure(root: &Path, excluded: &[PathBuf]) -> u64 {
    let kept = |entry: &walkdir::DirEntry| !excluded.iter().any(|path| entry.path() == path);
    let walk = WalkDir::new(root).into_iter().filter_entry(kept);
    let files = walk
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok());
    files.filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// The names of the file and its note without their endings: the project and the date, and a
/// number from the second export of the day on.
fn stems<'a>(project: &'a str, date: &'a str) -> impl Iterator<Item = String> + 'a {
    (1..=SAME_DAY).map(move |number| match number {
        1 => format!("{project}-{date}"),
        _ => format!("{project}-{date}-{number}"),
    })
}
/// The sizes Docker gives for these volumes, and the names of those it gives none for.
fn sizes(volumes: &[String]) -> (u64, Vec<String>) {
    if volumes.is_empty() {
        return (0, vec![]);
    }
    let known = crate::docker::volume_sizes().unwrap_or_default();
    let mut unknown = Vec::new();
    let mut total = 0;
    for volume in volumes {
        match known.get(volume).copied().flatten() {
            Some(bytes) => total += bytes,
            None => unknown.push(volume.clone()),
        }
    }
    (total, unknown)
}

/// Saves the project and the named volumes into one new file in `request.to`, with a note
/// beside it. The password is the first line of `typed`. Progress goes to `progress` as it
/// arrives, one JSON object per line, in the stages `init`, `backup`, `prove`, `pack` and
/// `check`.
pub fn export(
    config: &Path,
    request: &Export,
    typed: &mut dyn BufRead,
    progress: &mut (dyn Write + Send),
) -> io::Result<Exported> {
    let started = Instant::now();
    // Read before a stop is watched for: a Ctrl-C while the password is awaited ends the
    // program.
    let password = password(typed)?;
    let _stop = Watch::start();
    let root = request.project.canonicalize().map_err(|e| {
        io::Error::other(format!(
            "Папка проекта {} недоступна: {e}",
            request.project.display()
        ))
    })?;
    let name = root.file_name().and_then(|name| name.to_str());
    let Some(name) = name.filter(|_| root.is_dir()) else {
        return Err(io::Error::other(format!(
            "{} не папка проекта.",
            root.display()
        )));
    };
    let to = request.to.canonicalize().ok().filter(|to| to.is_dir());
    let to = to.ok_or_else(|| {
        io::Error::other(format!(
            "Папка выгрузки {} не найдена или это не папка.",
            request.to.display()
        ))
    })?;
    if to.starts_with(&root) {
        return Err(io::Error::other(format!(
            "Папка выгрузки {} лежит внутри папки проекта: файл попал бы в саму выгрузку и \
             ушёл бы вместе с проектом. Выберите папку вне проекта.",
            to.display()
        )));
    }
    let excluded = request.excludes.iter();
    let excluded = excluded.map(|path| backup::inside(&root, path));
    let excluded = excluded.collect::<io::Result<Vec<_>>>()?;
    let restic_version = Restic::version(&Restic::binary()?)?;
    let moment = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let (taken_at, taken_at_ns) = (moment.as_secs(), u64::try_from(moment.as_nanos()).ok());
    let (stamp, seen) = (metadata_stamp(&root)?, git::observe(&root));
    let tidied = tidy(&to, "export", progress);
    // The repository and then the file each take about as much as what is saved.
    let measured = measure(&root, &excluded);
    let (volumes, unknown) = sizes(request.volumes);
    fits(&to, 2 * (measured + volumes), &unknown)?;

    let work = Work::create(&to, "export")?;
    let repo = work.path().join("repo");
    Meter::start(progress, ("init", "repository"), (None, None));
    let settings = Settings::load(config).ok().flatten();
    let compression = settings
        .map(|settings| settings.compression)
        .unwrap_or_default();
    let restic = Restic::apart(&repo, compression, password)?;
    restic.each(&["init"], &mut |_| {}, None)?;
    let backup = Backup {
        project: &root,
        excludes: &excluded,
        volumes: request.volumes,
        label: request.label,
    };
    Meter::start(progress, ("backup", "project"), (Some(measured), None));
    let report = backup::save(&restic, &backup, progress)?;
    let ids: Vec<&str> = report.snapshots.iter().map(|s| s.id.as_str()).collect();
    let count = Some(ids.len() as u64);
    Meter::start(
        progress,
        ("prove", "snapshots"),
        (Some(report.bytes), count),
    );
    upkeep::proven(&restic, &ids)?;

    let snapshots = report.snapshots.iter().map(|saved| Part {
        id: saved.id.clone(),
        kind: match saved.volume {
            Some(_) => Content::Volume,
            None => Content::Folder,
        },
        name: saved.volume.clone().unwrap_or_else(|| name.into()),
        created: saved.created.clone(),
        in_use: saved.in_use,
        fingerprint: saved.fingerprint,
    });
    let manifest = Manifest {
        format: FORMAT,
        project: name.into(),
        root: root.clone(),
        taken_at,
        taken_at_ns,
        stamp: stamp.clone(),
        git: Digests {
            refs: seen.refs,
            tree: seen.tree,
        },
        snapshots: snapshots.collect(),
        excluded,
        bytes: report.bytes,
        tool: format!("qtclean {}", env!("CARGO_PKG_VERSION")),
        restic: restic_version,
    };
    let written = serde_json::to_vec_pretty(&manifest)?;
    let pieces = packing::pieces(&repo)?;
    // The repository is on the disk now, so the room the file needs is known.
    let need = packing::weight(&pieces) + 512 * pieces.len() as u64 + SLACK;
    fits(&to, need, &[])?;
    let packed = work.path().join("export.tar");
    packing::pack(&repo, &pieces, (&written, taken_at), &packed, progress)?;
    let (sha256, bytes) = packing::check(&packed, &repo, &pieces, &written, progress)?;

    let date = local(taken_at).0;
    let sizes: Vec<u64> = report.snapshots.iter().map(|saved| saved.bytes).collect();
    // The note names the file it is written for, and every pair of names it may get is tried.
    let mut file = None;
    for stem in stems(name, &date) {
        let file_name = format!("{stem}.qtclean.tar");
        // Both names are looked at before either is claimed: a kill between the two claims
        // must not leave this file beside a note that is not its own.
        let taken = |name: &str| fs::symlink_metadata(to.join(name)).is_ok();
        if taken(&file_name) || taken(&format!("{stem}.qtclean.md")) {
            continue;
        }
        let text = Note {
            manifest: &manifest,
            file: &file_name,
            bytes,
            sizes: &sizes,
            sha256: &sha256,
            label: request.label,
            warnings: &report.warnings,
        }
        .text();
        let drafted = work.path().join("note.md");
        fs::File::create(&drafted).and_then(|mut draft| {
            draft.write_all(text.as_bytes())?;
            draft.sync_all()
        })?;
        // The last moment a request to stop is heeded: after it the file and the note are in
        // place.
        halted()?;
        let placed = to.join(&file_name);
        if !claim(&packed, &placed)? {
            continue;
        }
        if claim(&drafted, &placed.with_extension("md"))? {
            file = Some(placed);
            break;
        }
        // The note's name is taken: the file goes back and the next pair is tried.
        fs::rename(&placed, &packed)?;
    }
    let file = file.ok_or_else(|| {
        io::Error::other(format!(
            "В папке {} уже {SAME_DAY} выгрузок проекта {name} за этот день.",
            to.display()
        ))
    })?;
    let note = file.with_extension("md");
    // The new names reach the disk with the folder that holds them.
    let _ = fs::File::open(&to).and_then(|folder| folder.sync_all());
    let mut warnings = [tidied, report.warnings.clone()].concat();
    let leftover = work.path().to_owned();
    drop(work);
    if leftover.exists() {
        warnings.push(format!(
            "Рабочая папка {} не удалилась: удалите её сами.",
            leftover.display()
        ));
    }
    Ok(Exported {
        file,
        note,
        bytes,
        saved: report.bytes,
        sha256,
        snapshots: manifest.snapshots,
        stamp,
        took_seconds: started.elapsed().as_secs_f64(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> io::Result<String> {
        password(&mut text.as_bytes())
    }

    #[test]
    fn a_password_is_one_line_as_long_as_the_archive_asks() {
        assert_eq!(typed("пароль выгрузки 42\n").unwrap(), "пароль выгрузки 42");
        assert_eq!(typed("twelve-chars\r\nnext\n").unwrap(), "twelve-chars");
        assert!(
            typed("elevenchars\n")
                .unwrap_err()
                .to_string()
                .contains("не короче 12")
        );
        for refused in [
            "",
            " leading-space-1\n",
            "trailing-space-1 \n",
            "tab\tinside-123\n",
        ] {
            assert!(typed(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_names_of_one_day_are_numbered_from_the_second_on() {
        let names: Vec<String> = stems("notes", "2027-01-15").take(3).collect();
        assert_eq!(
            names,
            [
                "notes-2027-01-15",
                "notes-2027-01-15-2",
                "notes-2027-01-15-3"
            ]
        );
    }
}
