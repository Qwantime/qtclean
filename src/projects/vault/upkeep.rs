//! Looking after the repository: removing one snapshot and proving that the rest is sound.

use super::{process::Watch, restic::Restic, snapshot::Snapshot};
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
    /// `structure`, or `data` when every stored block was read and its hash compared.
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
pub fn forget(config: &Path, snapshot: &str) -> io::Result<Forgotten> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    // The full id: a prefix could come to match another snapshot.
    let snapshot = Snapshot::find(&restic, snapshot)?;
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

/// Checks the repository structure, and with `full` reads all stored data. For a snapshot it
/// also confirms that restic lists it and can walk every folder in it.
pub fn verify(config: &Path, snapshot: Option<&str>, full: bool) -> io::Result<Verified> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    let snapshot = snapshot.map(|id| Snapshot::find(&restic, id)).transpose()?;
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
    let listed = match snapshot {
        Some(snapshot) => {
            let (mut files, mut bytes) = (0, 0);
            let mut each = |line: &[u8]| {
                let node = serde_json::from_slice::<Value>(line).unwrap_or_default();
                if node["message_type"] == "node" && node["type"] == "file" {
                    files += 1;
                    bytes += node["size"].as_u64().unwrap_or(0);
                }
            };
            restic.each(&["--no-lock", "ls", snapshot.id()], &mut each, None)?;
            Some(Listed {
                id: snapshot.id().into(),
                short_id: snapshot.short_id().into(),
                time: snapshot.time().into(),
                files,
                bytes,
            })
        }
        None => None,
    };
    Ok(Verified {
        checked: if full { "data" } else { "structure" },
        errors,
        snapshot: listed,
        duration_seconds: started.elapsed().as_secs_f64(),
    })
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
