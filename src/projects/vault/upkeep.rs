//! Looking after the repository: removing one snapshot and proving that the rest is sound.

use super::{
    process::Watch,
    restic::Restic,
    snapshot::{Kind, Snapshot},
};
use serde::Serialize;
use serde_json::Value;
use std::{io, path::Path, time::Instant};
use walkdir::WalkDir;

#[derive(Serialize)]
pub struct Forgotten {
    snapshot: String,
    short_id: String,
    /// By how much the repository folder shrank.
    freed_bytes: u64,
    duration_seconds: f64,
}
#[derive(Serialize)]
pub struct Verified {
    /// `structure`, or `data` when every stored block was read and its hash compared, or
    /// `snapshot` when every block of this one snapshot was.
    checked: &'static str,
    errors: u64,
    snapshot: Option<Listed>,
    duration_seconds: f64,
}
#[derive(Serialize)]
struct Listed {
    id: String,
    short_id: String,
    time: String,
    files: u64,
    bytes: u64,
}

fn size(folder: &Path) -> u64 {
    let files = WalkDir::new(folder).into_iter().filter_map(Result::ok);
    files
        .filter_map(|entry| entry.metadata().ok())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum()
}

/// Removes this one snapshot and the data only it needed. restic decides how much of the
/// freed space is worth repacking now, so the folder may shrink by less than the snapshot.
/// A snapshot of a cut Git history goes only with `history`: that history cannot come back
/// without it.
pub fn forget(config: &Path, snapshot: &str, history: bool) -> io::Result<Forgotten> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    // The full id: a prefix could come to match another snapshot.
    let snapshot = Snapshot::find(&restic, snapshot)?;
    if snapshot.kind() == Kind::History && !history {
        let project = snapshot.tagged("project").unwrap_or_default();
        return Err(io::Error::other(format!(
            "В этом снимке история Git проекта {project}: без него её не вернуть."
        )));
    }
    let before = size(restic.folder());
    restic.each(&["forget", snapshot.id()], &mut |_| {}, None)?;
    // Two steps, so a failure of the second one says truthfully what has already happened.
    restic.each(&["prune"], &mut |_| {}, None).map_err(|e| {
        io::Error::other(format!(
            "Снимок {} удалён, но место в хранилище не освобождено. {e}",
            snapshot.short_id()
        ))
    })?;
    Ok(Forgotten {
        snapshot: snapshot.id().into(),
        short_id: snapshot.short_id().into(),
        freed_bytes: before.saturating_sub(size(restic.folder())),
        duration_seconds: started.elapsed().as_secs_f64(),
    })
}

/// Checks the repository structure, with `full` also all stored data, and counts the errors.
fn check(restic: &Restic, full: bool) -> io::Result<u64> {
    let mut args = vec!["check"];
    if full {
        args.push("--read-data");
    }
    let mut errors = 0;
    let mut each = |line: &[u8]| {
        let message = serde_json::from_slice::<Value>(line).unwrap_or_default();
        if message["message_type"] == "summary" {
            errors = message["num_errors"].as_u64().unwrap_or(0);
        }
    };
    restic.each(&args, &mut each, None)?;
    Ok(errors)
}
/// Walks every folder of a snapshot and counts what it holds.
fn walk(restic: &Restic, snapshot: &Snapshot) -> io::Result<Listed> {
    let (mut files, mut bytes) = (0, 0);
    let mut each = |line: &[u8]| {
        let node = serde_json::from_slice::<Value>(line).unwrap_or_default();
        if node["message_type"] == "node" && node["type"] == "file" {
            files += 1;
            bytes += node["size"].as_u64().unwrap_or(0);
        }
    };
    restic.each(&["--no-lock", "ls", snapshot.id()], &mut each, None)?;
    Ok(Listed {
        id: snapshot.id().into(),
        short_id: snapshot.short_id().into(),
        time: snapshot.time().into(),
        files,
        bytes,
    })
}

/// Checks the repository structure, and with `full` reads all stored data. For a snapshot it
/// also confirms that restic lists it and can walk every folder in it.
pub fn verify(config: &Path, snapshot: Option<&str>, full: bool) -> io::Result<Verified> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    let snapshot = snapshot.map(|id| Snapshot::find(&restic, id)).transpose()?;
    let errors = check(&restic, full)?;
    let listed = snapshot.map(|snapshot| walk(&restic, &snapshot));
    Ok(Verified {
        checked: if full { "data" } else { "structure" },
        errors,
        snapshot: listed.transpose()?,
        duration_seconds: started.elapsed().as_secs_f64(),
    })
}

/// Proves that these snapshots can be given back, before what they were taken of is removed.
/// The repository structure is checked once. Then restic walks every folder of each snapshot
/// and reads all of its data back, comparing every block with its hash; nothing is kept of
/// what was read. Reading the whole repository instead would take as long as it is large.
pub fn prove(config: &Path, snapshots: &[&str]) -> io::Result<Vec<Verified>> {
    let _stop = Watch::start();
    proven(&Restic::open(config)?, snapshots)
}
/// The proof in the given repository. The caller watches for a request to stop.
pub(super) fn proven(restic: &Restic, snapshots: &[&str]) -> io::Result<Vec<Verified>> {
    let find = |id: &&str| Snapshot::find(restic, id);
    let found = snapshots.iter().map(find).collect::<io::Result<Vec<_>>>()?;
    let errors = check(restic, false)?;
    if errors > 0 {
        return Err(io::Error::other(format!(
            "Проверка хранилища нашла ошибки: {errors}. Снимкам в нём нельзя доверять."
        )));
    }
    let proven = found.iter().map(|snapshot| {
        let started = Instant::now();
        let listed = walk(restic, snapshot)?;
        restic.dump(snapshot.id(), "/", None)?;
        Ok(Verified {
            checked: "snapshot",
            errors,
            snapshot: Some(listed),
            duration_seconds: started.elapsed().as_secs_f64(),
        })
    });
    proven.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_weighs_the_sum_of_its_files() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("data/ab")).unwrap();
        std::fs::write(folder.path().join("config"), [0u8; 10]).unwrap();
        std::fs::write(folder.path().join("data/ab/pack"), [0u8; 300]).unwrap();
        assert_eq!(size(folder.path()), 310);
        assert_eq!(size(&folder.path().join("missing")), 0);
    }
}
