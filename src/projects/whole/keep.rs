//! What stands in for a project once it is gone: a snapshot into the archive, an export the
//! owner made before, or nothing. Without a choice it is the archive: nothing is ever left
//! unsaved unless the owner asks for exactly that. An export stands in only as it was made: the plan checks it
//! against the project as it is now, and the removal reads the whole file once more before
//! anything goes. Without either, nothing that cannot be undone happens: the folder goes to
//! the Trash, and the project's Docker objects stay.

use crate::vault::{self, Fingerprint, Manifest, Part};
use serde::{Serialize, Serializer};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    str::FromStr,
};
use walkdir::WalkDir;

/// What stands in for the project once it is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    /// A snapshot into the archive, taken and proven before the first removal.
    Archive,
    /// Nothing is saved: the folder goes to the Trash, the project's Docker objects stay.
    Nothing,
    /// An export made before, proven again before the first removal.
    Export(PathBuf),
}
impl Keep {
    fn word(&self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Nothing => "none",
            Self::Export(_) => "export",
        }
    }
}
impl FromStr for Keep {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "archive" => Ok(Self::Archive),
            "none" => Ok(Self::Nothing),
            _ => match text.strip_prefix("export:").filter(|path| !path.is_empty()) {
                Some(path) => Ok(Self::Export(path.into())),
                None => Err("ожидается archive, none или export:<путь к файлу выгрузки>".into()),
            },
        }
    }
}
impl Serialize for Keep {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

/// What the look found to stand in for the project.
pub(super) enum Keeping {
    Archive,
    Nothing,
    Export(Box<Held>),
}
impl Keeping {
    pub(super) fn choice(&self) -> Keep {
        match self {
            Self::Archive => Keep::Archive,
            Self::Nothing => Keep::Nothing,
            Self::Export(held) => Keep::Export(held.file.clone()),
        }
    }
}
/// An export file as the look found it.
pub(super) struct Held {
    pub file: PathBuf,
    /// What the file holds, or why it is not an export.
    pub manifest: Result<Manifest, String>,
    /// The SHA-256 the note beside the file records, or why it could not be read.
    pub noted: Result<String, String>,
    /// A path of the project changed after the export began.
    pub changed: Option<PathBuf>,
    /// Paths the export left out that are still there and that no build brings back.
    pub missed: Vec<PathBuf>,
    /// The fingerprint, as it is now, of each volume of the project the export holds, or
    /// why it could not be taken.
    pub prints: BTreeMap<String, Result<Fingerprint, String>>,
    /// No image on this computer can look into a volume, and a plan does not download one.
    pub no_image: bool,
}
/// The export a second look is given: the manifest proven from the bytes that were hashed,
/// and their SHA-256. The file is not opened again.
pub(super) type Given<'a> = (&'a Manifest, &'a str);
impl Held {
    /// Reads the manifest and the note of `file`, unless they are `given`, and compares the
    /// export with the project at `root`, whose build folders are `restorable`.
    pub(super) fn read(
        file: &Path,
        given: Option<Given>,
        root: &Path,
        restorable: &BTreeMap<PathBuf, (Option<u64>, bool)>,
    ) -> Self {
        let file = file.canonicalize().unwrap_or_else(|_| file.to_owned());
        let (manifest, noted) = match given {
            Some((manifest, sha256)) => (Ok(manifest.clone()), Ok(sha256.to_owned())),
            None if file.is_file() => (
                vault::manifest(&file).map_err(|e| e.to_string()),
                vault::noted_sha256(&file).map_err(|e| e.to_string()),
            ),
            None => (
                Err(format!("Файл выгрузки {} не найден.", file.display())),
                vault::noted_sha256(&file).map_err(|e| e.to_string()),
            ),
        };
        let (mut changed, mut missed) = (None, vec![]);
        if let Ok(manifest) = &manifest
            && manifest.root == root
        {
            let since = u128::from(manifest.taken_at) * 1_000_000_000;
            let since = manifest.taken_at_ns.map_or(since, u128::from);
            changed = later(root, &manifest.excluded, since);
            let missing = |path: &&PathBuf| !restorable.contains_key(*path) && path.exists();
            missed = manifest.excluded.iter().filter(missing).cloned().collect();
        }
        Self {
            file,
            manifest,
            noted,
            changed,
            missed,
            prints: BTreeMap::new(),
            no_image: false,
        }
    }
    /// Takes the fingerprint of each volume of the project the export holds. A volume that
    /// is not the project's stays, so it needs none.
    pub(super) fn print(&mut self, ours: &[String]) {
        let Ok(manifest) = &self.manifest else {
            return;
        };
        let held = manifest.snapshots.iter().skip(1).map(|part| &part.name);
        let held: Vec<String> = held.filter(|name| ours.contains(name)).cloned().collect();
        if held.is_empty() {
            return;
        }
        self.prints = match vault::fingerprints(&held) {
            Ok(prints) => prints,
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                self.no_image = true;
                BTreeMap::new()
            }
            Err(e) => held
                .into_iter()
                .map(|name| (name, Err(e.to_string())))
                .collect(),
        };
    }
}

/// The first file or folder of the project, outside the paths the export left out, whose
/// last change came after the moment the export began, in nanoseconds. A change Git does not
/// see, such as a file written again with changes it already had, is seen here.
fn later(root: &Path, excluded: &[PathBuf], since: u128) -> Option<PathBuf> {
    let kept = |entry: &walkdir::DirEntry| !excluded.iter().any(|path| entry.path() == path);
    let walk = WalkDir::new(root).into_iter().filter_entry(kept);
    let changed = |entry: walkdir::DirEntry| {
        let metadata = std::fs::symlink_metadata(entry.path()).ok()?;
        #[cfg(unix)]
        let at = {
            use std::os::unix::fs::MetadataExt;
            let seconds = u128::try_from(metadata.ctime()).ok()?;
            seconds * 1_000_000_000 + u128::try_from(metadata.ctime_nsec()).ok()?
        };
        #[cfg(not(unix))]
        let at = metadata
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        (at > since).then(|| entry.into_path())
    };
    walk.filter_map(Result::ok).find_map(changed)
}

/// The export as the plan shows it.
#[derive(Serialize)]
pub(super) struct ExportFile {
    pub file: PathBuf,
    /// When the export began, in Unix seconds.
    pub taken_at: Option<u64>,
    /// The project's volumes the export holds.
    pub volumes: Vec<String>,
    /// Paths the export left out.
    pub excluded: Vec<PathBuf>,
    /// The SHA-256 the note beside the file records. The file must still have it when the
    /// removal begins.
    pub sha256: Option<String>,
    /// The manifest as the plan read it: the file read whole at the removal must hold it.
    #[serde(skip)]
    pub manifest: Option<Manifest>,
    /// The fingerprints of the volumes the export holds, as they are now.
    #[serde(skip)]
    pub prints: BTreeMap<String, Result<Fingerprint, String>>,
    /// No local image could look into the volumes.
    #[serde(skip)]
    pub no_image: bool,
}
impl ExportFile {
    /// The volume of this name the export holds, with what it recorded about it.
    pub(super) fn volume(&self, name: &str) -> Option<&Part> {
        self.manifest.as_ref()?.volume(name)
    }
}
/// A moment as the Docker engine spells it, in nanoseconds since 1970.
pub(super) fn instant(spelled: &str) -> Option<i128> {
    let at = chrono::DateTime::parse_from_rfc3339(spelled).ok()?;
    Some(i128::from(at.timestamp()) * 1_000_000_000 + i128::from(at.timestamp_subsec_nanos()))
}
/// The export a removal stood on: read whole and found as noted.
#[derive(Serialize)]
pub(super) struct Proven {
    file: PathBuf,
    pub sha256: String,
    /// The manifest in the bytes that were read, for the second look.
    #[serde(skip)]
    pub manifest: Manifest,
}

/// The export file read whole: its manifest from the bytes that were hashed, their SHA-256,
/// and the SHA-256 its note records now.
pub(super) struct Reading {
    pub manifest: Manifest,
    pub sha256: String,
    pub noted: String,
}
/// Reads the file whole, once, and stops early when `stop` says so.
pub(super) fn read(file: &Path, stop: &dyn Fn() -> bool) -> io::Result<Reading> {
    let noted = vault::noted_sha256(file)?;
    let (manifest, sha256) = vault::read_whole(file, stop)?;
    Ok(Reading {
        manifest,
        sha256,
        noted,
    })
}
/// The file read before the first removal stands in only if it is what the plan was
/// confirmed with: the SHA-256 its note records and the plan sealed, and the manifest the
/// plan checked against the project.
pub(super) fn prove(
    reading: Reading,
    file: &Path,
    sealed: &str,
    planned: Option<&Manifest>,
) -> io::Result<Proven> {
    if reading.sha256 != reading.noted || reading.noted != sealed {
        return Err(io::Error::other(
            "Файл выгрузки не совпадает с SHA-256 из заметки рядом с ним: он повреждён или \
             заменён. Ничего не удалено.",
        ));
    }
    if planned != Some(&reading.manifest) {
        return Err(io::Error::other(
            "Описание в файле выгрузки не то, что проверял план. Запросите план заново. \
             Ничего не удалено.",
        ));
    }
    Ok(Proven {
        file: file.to_owned(),
        sha256: reading.sha256,
        manifest: reading.manifest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_a_word_or_an_export_file() {
        assert_eq!("archive".parse(), Ok(Keep::Archive));
        assert_eq!("none".parse(), Ok(Keep::Nothing));
        let file = "/Users/me/Exports/atlas-2026-12-19.qtclean.tar";
        assert_eq!(
            format!("export:{file}").parse(),
            Ok(Keep::Export(file.into()))
        );
        for wrong in ["", "export", "export:", "snapshot", "Archive"] {
            assert!(wrong.parse::<Keep>().is_err(), "{wrong}");
        }
        assert_eq!(serde_json::to_value(Keep::Nothing).unwrap(), "none");
    }

    #[test]
    fn a_change_after_the_export_is_found_outside_what_it_left_out() {
        let nanos = || {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            now.unwrap().as_nanos()
        };
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        // A file's times come from the system's clock as of its last tick, which on Linux is
        // some milliseconds behind the clock a program reads: the moment is a second early.
        let made = nanos() - 1_000_000_000;
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("target/app"), "binary").unwrap();
        assert_eq!(later(&root, &[], nanos()), None);
        // Everything here is newer than the moment before it was made.
        let found = later(&root, &[root.join("target")], made).unwrap();
        assert!(
            !found.starts_with(root.join("target")),
            "{}",
            found.display()
        );
        let target = root.join("target");
        assert_eq!(later(&target, std::slice::from_ref(&target), made), None);
    }
}
