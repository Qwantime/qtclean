//! The export file: a restic repository packed into one tar, with its manifest `export.json`
//! as the first entry and in the clear. The manifest tells what the file holds without the
//! password, so a file can be recognised, listed and matched to its project before it is
//! opened.
//!
//! An export makes one, with a note beside it; an import brings one back. Both pack or unpack
//! the repository themselves and keep their work in a hidden folder until they are done.

mod export;
mod import;
mod note;
mod packing;
mod work;

pub use export::{Export, Exported, export};
pub use import::{Import, Imported, VolumeTarget, import};
pub use note::noted_sha256;

use super::{fingerprint::Fingerprint, volume::named};
use crate::model::{feed, hex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};
use tar::Archive;

/// The one format this version writes and reads.
pub const FORMAT: u64 = 1;
pub(super) const MANIFEST: &str = "export.json";
/// A manifest takes a few kilobytes.
const LARGEST: u64 = 1 << 20;
/// Reads and writes of a whole file go through a buffer of this size.
pub(super) const BUFFER: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u64,
    /// The name of the project folder.
    pub project: String,
    pub root: PathBuf,
    /// Unix time the export began.
    pub taken_at: u64,
    /// The same moment in nanoseconds. Exports made before it was written have none.
    #[serde(default)]
    pub taken_at_ns: Option<u64>,
    /// The metadata stamp of the project folder when the export began.
    pub stamp: String,
    pub git: Digests,
    /// The project folder first, then one per Docker volume.
    pub snapshots: Vec<Part>,
    /// Paths left out, in full.
    pub excluded: Vec<PathBuf>,
    /// What was saved, before deduplication and compression.
    pub bytes: u64,
    /// `qtclean <version>`.
    pub tool: String,
    /// The version of restic that wrote the repository.
    pub restic: String,
}
/// Digests of the Git refs and of the working tree listing, as the whole-project plan seals
/// them. `None` where there is no repository or Git did not answer.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Digests {
    pub refs: Option<String>,
    pub tree: Option<String>,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub kind: Content,
    /// The name of the project folder or of the volume.
    pub name: String,
    /// When Docker says the volume was created, as it spells it.
    #[serde(default)]
    pub created: Option<String>,
    /// A running container had the volume mounted while it was read, or the volume changed
    /// while it was read: the copy may have caught its data in the middle of a write.
    #[serde(default)]
    pub in_use: bool,
    /// What the volume looked like when it was read, in Docker's own clock.
    #[serde(default)]
    pub fingerprint: Option<Fingerprint>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    Folder,
    Volume,
}
impl Manifest {
    /// The snapshot of the project folder.
    pub fn folder(&self) -> Option<&Part> {
        self.snapshots
            .iter()
            .find(|part| part.kind == Content::Folder)
    }
    /// The snapshot of the volume with this name.
    pub fn volume(&self, name: &str) -> Option<&Part> {
        let volume = |part: &&Part| part.kind == Content::Volume && part.name == name;
        self.snapshots.iter().find(volume)
    }
    /// Exactly one folder, first, then volumes with names Docker takes, each under a full
    /// snapshot id.
    fn checked(self) -> io::Result<Self> {
        let hexadecimal = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
        let sound_part = |(at, part): (usize, &Part)| {
            let named = match part.kind {
                Content::Folder => at == 0,
                Content::Volume => at > 0 && named(&part.name).is_ok(),
            };
            named && part.id.len() == 64 && part.id.bytes().all(hexadecimal)
        };
        let sound = !self.project.is_empty()
            && self.root.is_absolute()
            && !self.snapshots.is_empty()
            && self.snapshots.iter().enumerate().all(sound_part);
        if sound {
            Ok(self)
        } else {
            Err(io::Error::other(
                "Описание выгрузки export.json повреждено: в нём нет снимка папки проекта или \
                 снимки названы неверно.",
            ))
        }
    }
}

/// The manifest from the first entry of an export file.
pub(super) fn read(
    entry: Option<io::Result<tar::Entry<impl Read>>>,
    file: &Path,
) -> io::Result<Manifest> {
    let alien = || {
        io::Error::other(format!(
            "{} — не файл выгрузки QtClean: он не начинается с описания {MANIFEST}.",
            file.display()
        ))
    };
    let Some(Ok(mut entry)) = entry else {
        return Err(alien());
    };
    let named = entry.path().is_ok_and(|path| path == Path::new(MANIFEST));
    if !named || !entry.header().entry_type().is_file() || entry.size() > LARGEST {
        return Err(alien());
    }
    let mut raw = Vec::new();
    entry.read_to_end(&mut raw)?;
    let value: Value = serde_json::from_slice(&raw).map_err(|_| alien())?;
    match value["format"].as_u64() {
        Some(FORMAT) => {}
        Some(other) => {
            return Err(io::Error::other(format!(
                "Файл выгрузки записан в формате {other}, а эта версия QtClean читает только \
                 формат {FORMAT}. Обновите QtClean."
            )));
        }
        None => return Err(alien()),
    }
    let manifest: Manifest = serde_json::from_value(value)
        .map_err(|e| io::Error::other(format!("Описание выгрузки {MANIFEST} повреждено: {e}")))?;
    manifest.checked()
}
pub(super) fn open(file: &Path) -> io::Result<BufReader<File>> {
    let opened = File::open(file)
        .map_err(|e| io::Error::other(format!("Файл {} не открылся: {e}", file.display())))?;
    Ok(BufReader::with_capacity(BUFFER, opened))
}

/// What an export file holds, read from its first entry: no password is needed and the rest
/// of the file is not read.
pub fn manifest(file: &Path) -> io::Result<Manifest> {
    let mut archive = Archive::new(open(file)?);
    let mut entries = archive.entries()?;
    read(entries.next(), file)
}

/// A reader that hashes and counts what passes through it, and fails once `stop` says so.
pub(super) struct Hashed<'a, R> {
    inner: R,
    hash: Sha256,
    read: u64,
    stop: &'a dyn Fn() -> bool,
}
impl<'a, R> Hashed<'a, R> {
    pub(super) fn new(inner: R, stop: &'a dyn Fn() -> bool) -> Self {
        Self {
            inner,
            hash: Sha256::new(),
            read: 0,
            stop,
        }
    }
    /// The SHA-256 of all that was read, in lowercase hexadecimal, and how many bytes it was.
    pub(super) fn sum(self) -> (String, u64) {
        (hex(self.hash.finalize()), self.read)
    }
}
impl<R: Read> Read for Hashed<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Not `Interrupted`: readers retry on that.
        if (self.stop)() {
            return Err(io::Error::other("Чтение файла выгрузки остановлено."));
        }
        let read = self.inner.read(buf)?;
        self.hash.update(&buf[..read]);
        self.read += read as u64;
        Ok(read)
    }
}

/// The manifest and the SHA-256 of the whole file, both from one reading of it: the manifest
/// is the one in the bytes that were hashed. `stop` ends the reading early.
pub fn read_whole(file: &Path, stop: &dyn Fn() -> bool) -> io::Result<(Manifest, String)> {
    let mut reader = Hashed::new(open(file)?, stop);
    let manifest = {
        let mut archive = Archive::new(&mut reader);
        let mut entries = archive.entries()?;
        read(entries.next(), file)?
    };
    io::copy(&mut reader, &mut io::sink())?;
    let (sha256, _) = reader.sum();
    Ok((manifest, sha256))
}

/// The SHA-256 of the whole file, in lowercase hexadecimal.
pub fn sha256(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    feed(&mut open(file)?, &mut hash)?;
    Ok(hex(hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(snapshots: Value) -> Value {
        json!({"format": 1, "project": "atlas", "root": "/Work/atlas", "taken_at": 1,
            "stamp": "1:2:3", "git": {"refs": null, "tree": null}, "snapshots": snapshots,
            "excluded": [], "bytes": 1, "tool": "qtclean 0.7.0", "restic": "0.19.1"})
    }
    fn part(kind: &str, name: &str) -> Value {
        json!({"id": "0f".repeat(32), "kind": kind, "name": name})
    }
    fn checked(snapshots: Value) -> io::Result<Manifest> {
        serde_json::from_value::<Manifest>(manifest(snapshots))
            .unwrap()
            .checked()
    }

    #[test]
    fn a_manifest_holds_one_folder_first_and_volumes_by_plain_names() {
        let both = checked(json!([part("folder", "atlas"), part("volume", "pg")])).unwrap();
        assert_eq!(both.folder().unwrap().name, "atlas");
        assert_eq!(both.volume("pg").unwrap().kind, Content::Volume);
        assert!(both.volume("atlas").is_none());
        for wrong in [
            json!([]),
            json!([part("volume", "pg"), part("folder", "atlas")]),
            json!([part("folder", "atlas"), part("folder", "notes")]),
            json!([part("folder", "atlas"), part("volume", "../etc")]),
            json!([{"id": "latest", "kind": "folder", "name": "atlas"}]),
        ] {
            assert!(checked(wrong.clone()).is_err(), "{wrong}");
        }
    }
}
