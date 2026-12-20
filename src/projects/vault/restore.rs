//! Unfolds a snapshot: a project into a folder, a volume stream into a Docker volume. Nothing
//! that already holds data is written over without an explicit request.

use super::{
    process::Watch,
    restic::Restic,
    snapshot::{Kind, Snapshot},
    volume::{Engine, HelperImage, named},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

/// Where a snapshot is unfolded.
pub enum Destination<'a> {
    /// A new or empty folder.
    Folder(&'a Path),
    /// The folder the snapshot was taken of, if it is gone or empty.
    Original,
    /// A Docker volume. `replace` allows emptying a volume that holds data.
    Volume { name: &'a str, replace: bool },
}
#[derive(Serialize)]
pub struct Report {
    snapshot: String,
    short_id: String,
    kind: Kind,
    /// The folder the files went to.
    target: Option<PathBuf>,
    /// The Docker volume the stream went to.
    volume: Option<String>,
    /// Files and folders written. A stream into a volume is not counted.
    entries: Option<u64>,
    bytes: Option<u64>,
    /// restic read every restored file back and compared it with the snapshot.
    verified: bool,
    /// The volume did not exist and was created.
    created: bool,
    /// The volume held data that was removed first.
    replaced: bool,
    helper_image: Option<HelperImage>,
    duration_seconds: f64,
}
impl Report {
    /// The report of a snapshot before anything is unfolded.
    pub(super) fn of(snapshot: &Snapshot) -> Self {
        Self {
            snapshot: snapshot.id().into(),
            short_id: snapshot.short_id().into(),
            kind: snapshot.kind(),
            target: None,
            volume: None,
            entries: None,
            bytes: snapshot.bytes(),
            verified: false,
            created: false,
            replaced: false,
            helper_image: None,
            duration_seconds: 0.0,
        }
    }
}
/// The last line restic prints for a restore. It leaves out a count that is zero.
#[derive(Deserialize)]
pub(super) struct Done {
    #[serde(default)]
    pub files_restored: u64,
    #[serde(default)]
    pub bytes_restored: u64,
}

pub(super) fn holds_data(folder: &Path) -> io::Result<bool> {
    match fs::read_dir(folder) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io::Error::other(format!(
            "{} не папка или недоступна: {e}",
            folder.display()
        ))),
    }
}

pub(super) fn into_folder(
    restic: &Restic,
    snapshot: &Snapshot,
    target: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<Done> {
    if holds_data(target)? {
        return Err(io::Error::other(format!(
            "Папка {} не пуста. Снимок разворачивается только в новую или пустую папку.",
            target.display()
        )));
    }
    let source = snapshot.source()?;
    // The snapshot keeps the full path of what it holds. Naming the folder inside it puts the
    // content straight into the target and leaves folders above the target untouched.
    let inside = match snapshot.kind() {
        Kind::Project | Kind::History => source,
        Kind::Volume => source.parent().unwrap_or(source),
    };
    let from = format!("{}:{}", snapshot.id(), inside.display());
    let to = target
        .to_str()
        .ok_or_else(|| io::Error::other("Путь назначения записан не в UTF-8."))?;
    let args = ["restore", &from, "--target", to, "--verify"];
    let followed = restic.follow::<Done>(&args, ("restore", "files"), progress);
    followed.and_then(|(ended, done)| match done {
        Some(done) if ended.code == Some(0) => Ok(done),
        _ => Err(restic.fail(&ended)),
    })
}

pub(super) fn into_volume(
    restic: &Restic,
    snapshot: &Snapshot,
    (volume, replace): (&str, bool),
    report: &mut Report,
) -> io::Result<()> {
    named(volume)?;
    let stream = snapshot.source()?;
    let stream = stream.to_str().filter(|_| snapshot.kind() == Kind::Volume);
    let Some(stream) = stream else {
        return Err(io::Error::other(format!(
            "Снимок {} хранит папку проекта, а не том. Разверните его в папку.",
            snapshot.short_id()
        )));
    };
    let docker = Engine::connect()?;
    report.helper_image = Some(docker.image());
    if !docker.exists(volume)? {
        docker.create(volume)?;
        report.created = true;
    }
    // The volume is examined as it is now, also when it was created a moment ago: Docker
    // answers "created" for a volume that something else has just made and filled.
    let users = docker.users(volume);
    if !users.is_empty() {
        return Err(io::Error::other(format!(
            "Том {volume} подключён к работающему контейнеру {}. Остановите его и повторите.",
            users.join(", ")
        )));
    }
    if !docker.is_empty(volume)? {
        if !replace {
            return Err(io::Error::other(format!(
                "Том {volume} не пуст. Чтобы заменить его содержимое, повторите с --replace."
            )));
        }
        // What the volume holds is gone for good once it is emptied, so the stream is first
        // read from end to end to prove that the repository can supply all of it.
        restic.dump(snapshot.id(), stream, None)?;
        docker.wipe(volume)?;
        report.replaced = true;
    }
    let (reader, writer) = io::pipe()?;
    let (dumped, unpacked) = thread::scope(|scope| {
        let dump = scope.spawn(|| restic.dump(snapshot.id(), stream, Some(writer)));
        let unpacked = docker.unpack(volume, reader);
        let dumped = dump
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("restic остановился.")));
        (dumped, unpacked)
    });
    // Either side may be the cause: restic stops when tar no longer reads, and tar complains of
    // a short stream when restic stops. Both are told, unless both say the same.
    let failure = match (
        unpacked.map_err(|e| e.to_string()),
        dumped.map_err(|e| e.to_string()),
    ) {
        (Ok(()), Ok(())) => return Ok(()),
        (Err(tar), Err(restic)) if tar != restic => format!("{tar} {restic}"),
        (Err(only), _) | (_, Err(only)) => only,
    };
    Err(io::Error::other(format!(
        "{failure} Том {volume} мог остаться заполненным не до конца."
    )))
}

/// Unfolds one snapshot and reports what was written.
pub fn restore(
    config: &Path,
    snapshot: &str,
    destination: Destination,
    progress: &mut (dyn Write + Send),
) -> io::Result<Report> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    let snapshot = Snapshot::find(&restic, snapshot)?;
    let mut report = Report::of(&snapshot);
    let folder = match destination {
        Destination::Volume { name, replace } => {
            into_volume(&restic, &snapshot, (name, replace), &mut report)?;
            report.volume = Some(name.into());
            None
        }
        Destination::Folder(folder) => Some(folder.to_path_buf()),
        Destination::Original if snapshot.kind() != Kind::Volume => {
            Some(snapshot.source()?.to_path_buf())
        }
        Destination::Original => {
            return Err(io::Error::other(format!(
                "Снимок {} хранит том Docker. Разверните его в том (--volume) или в папку \
                 (--target).",
                snapshot.short_id()
            )));
        }
    };
    if let Some(folder) = folder {
        let done = into_folder(&restic, &snapshot, &folder, progress);
        // What a failed restore has already written stays, and the folder is no longer empty.
        let done = done.map_err(|failure| match holds_data(&folder) {
            Ok(true) => io::Error::other(format!(
                "{failure} В папке {} осталась часть файлов: удалите её перед повтором.",
                folder.display()
            )),
            _ => failure,
        })?;
        report.entries = Some(done.files_restored);
        report.bytes = Some(done.bytes_restored);
        report.verified = true;
        report.target = Some(folder);
    }
    report.duration_seconds = started.elapsed().as_secs_f64();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_missing_or_empty_folder_is_free_to_write_into() {
        let base = tempfile::tempdir().unwrap();
        assert!(!holds_data(base.path()).unwrap());
        assert!(!holds_data(&base.path().join("new/deeper")).unwrap());
        fs::write(base.path().join(".DS_Store"), "").unwrap();
        assert!(holds_data(base.path()).unwrap());
        assert!(holds_data(&base.path().join(".DS_Store")).is_err());
    }
}
