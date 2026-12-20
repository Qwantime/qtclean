//! Packing the repository of an export into its file, reading the file back, and unpacking it
//! again. Unpacking takes plain files and folders inside one folder and nothing else.

use super::{BUFFER, Hashed, MANIFEST, Manifest, open, read};
use crate::{
    model::{feed, hex},
    projects::{
        sheet::shown,
        vault::{process::halted, restic::step},
    },
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use tar::{Archive, EntryType, Header};
use walkdir::WalkDir;

/// An export holds a few files per gigabyte: a file with more entries than this is not one.
const ENTRIES: u64 = 1_000_000;
/// How often a long step tells how far it is.
const PACE: Duration = Duration::from_millis(250);
/// The repository's folders in the order they are packed: what opens the repository first,
/// the data last, so an import checks the password before it unpacks the bulk.
const ORDER: [&str; 6] = ["config", "keys", "snapshots", "index", "locks", "data"];

/// One line of progress at the start of a step, then at most a few a second. The lines go
/// where the step tells them, which lets another step tell its own lines meanwhile.
pub(super) struct Meter {
    stage: &'static str,
    item: String,
    /// Bytes and entries in all, where they are known.
    total: (Option<u64>, Option<u64>),
    told: Instant,
}
impl Meter {
    pub(super) fn start(
        progress: &mut (dyn Write + Send),
        (stage, item): (&'static str, &str),
        total: (Option<u64>, Option<u64>),
    ) -> Self {
        let mut meter = Self {
            stage,
            item: item.into(),
            total,
            told: Instant::now(),
        };
        meter.tell(progress, (0, 0));
        meter
    }
    /// `done` is bytes and entries so far.
    pub(super) fn tick(&mut self, progress: &mut (dyn Write + Send), done: (u64, u64)) {
        if self.told.elapsed() >= PACE {
            self.tell(progress, done);
        }
    }
    fn tell(&mut self, progress: &mut (dyn Write + Send), (bytes, entries): (u64, u64)) {
        let (all, count) = self.total;
        let share = all.map(|all| {
            if all == 0 {
                1.0
            } else {
                bytes as f64 / all as f64
            }
        });
        let status = json!({"percent_done": share, "bytes_done": bytes, "total_bytes": all,
            "files_done": entries, "total_files": count});
        let _ = writeln!(progress, "{}", step(self.stage, &self.item, &status));
        self.told = Instant::now();
    }
}

/// One entry of the repository. A folder has no size.
pub(super) struct Piece {
    path: PathBuf,
    size: Option<u64>,
    mode: u32,
}
/// Every folder and file of the repository, in the order they are packed.
pub(super) fn pieces(repo: &Path) -> io::Result<Vec<Piece>> {
    let mut pieces = Vec::new();
    for entry in WalkDir::new(repo).min_depth(1) {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        let path = entry.path().strip_prefix(repo).map_err(io::Error::other)?;
        let size = match (metadata.is_dir(), metadata.is_file()) {
            (true, _) => None,
            (_, true) => Some(metadata.len()),
            _ => {
                return Err(io::Error::other(format!(
                    "В хранилище выгрузки {} — не файл и не папка.",
                    path.display()
                )));
            }
        };
        #[cfg(unix)]
        let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o777;
        #[cfg(not(unix))]
        let mode = if size.is_some() { 0o600 } else { 0o700 };
        let path = path.to_owned();
        pieces.push(Piece { path, size, mode });
    }
    let rank = |piece: &Piece| {
        let top = piece.path.components().next().map(Component::as_os_str);
        let rank = ORDER
            .iter()
            .position(|name| top.is_some_and(|top| top == *name));
        rank.unwrap_or(ORDER.len())
    };
    pieces.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.path.cmp(&b.path)));
    Ok(pieces)
}
/// The bytes of the repository's files.
pub(super) fn weight(pieces: &[Piece]) -> u64 {
    pieces.iter().filter_map(|piece| piece.size).sum()
}

fn header(size: Option<u64>, mode: u32, at: u64) -> Header {
    let mut header = Header::new_ustar();
    let kind = if size.is_some() {
        EntryType::Regular
    } else {
        EntryType::Directory
    };
    header.set_entry_type(kind);
    header.set_size(size.unwrap_or(0));
    header.set_mode(mode);
    header.set_mtime(at);
    header.set_uid(0);
    header.set_gid(0);
    header
}
/// Writes the manifest and then the repository into a new file `into`, which is on the disk
/// when this returns.
pub(super) fn pack(
    repo: &Path,
    pieces: &[Piece],
    (manifest, at): (&[u8], u64),
    into: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<()> {
    let file = OpenOptions::new().write(true).create_new(true).open(into)?;
    let mut tar = tar::Builder::new(BufWriter::with_capacity(BUFFER, file));
    let mut first = header(Some(manifest.len() as u64), 0o644, at);
    tar.append_data(&mut first, MANIFEST, manifest)?;
    let total = (Some(weight(pieces)), Some(pieces.len() as u64));
    let mut meter = Meter::start(progress, ("pack", "file"), total);
    let mut done = (0, 0);
    for piece in pieces {
        halted()?;
        let mut header = header(piece.size, piece.mode, at);
        match piece.size {
            None => tar.append_data(&mut header, &piece.path, io::empty())?,
            Some(size) => {
                let source = File::open(repo.join(&piece.path))?;
                // A shorter file would shift every entry after it.
                if source.metadata()?.len() != size {
                    return Err(io::Error::other(
                        "Хранилище выгрузки изменилось при упаковке.",
                    ));
                }
                tar.append_data(&mut header, &piece.path, source.take(size))?;
                done.0 += size;
            }
        }
        done.1 += 1;
        meter.tick(progress, done);
    }
    let file = tar.into_inner()?.into_inner().map_err(|e| e.into_error())?;
    file.sync_all()
}

/// restic names each file of these folders by the SHA-256 of its content.
const NAMED_BY_CONTENT: [&str; 4] = ["data", "index", "snapshots", "keys"];

/// Reads the file back: the manifest first and as written, then every entry of the repository
/// in its place, of its kind and size, each file restic names by its content with that
/// content, and nothing more. Returns the file's SHA-256 and size.
pub(super) fn check(
    file: &Path,
    repo: &Path,
    pieces: &[Piece],
    manifest: &[u8],
    progress: &mut (dyn Write + Send),
) -> io::Result<(String, u64)> {
    let size = fs::metadata(file)?.len();
    let reader = Hashed::new(open(file)?, &|| false);
    let mut archive = Archive::new(reader);
    let wrong = |what: &str| io::Error::other(format!("Файл выгрузки записан с ошибкой: {what}."));
    {
        let total = (Some(size), Some(pieces.len() as u64 + 1));
        let mut meter = Meter::start(progress, ("check", "file"), total);
        let mut entries = archive.entries()?;
        let mut first = entries.next().ok_or_else(|| wrong("он пуст"))??;
        let mut held = Vec::new();
        first.read_to_end(&mut held)?;
        if first.path()? != Path::new(MANIFEST) || held != manifest {
            return Err(wrong("описание в нём не то, что записано"));
        }
        let (mut expected, mut done) = (pieces.iter(), (held.len() as u64, 1));
        for entry in entries {
            halted()?;
            let mut entry = entry?;
            let piece = expected
                .next()
                .ok_or_else(|| wrong("в нём лишняя запись"))?;
            let kind = entry.header().entry_type();
            let size = kind.is_file().then(|| entry.size());
            if entry.path()? != piece.path
                || size != piece.size
                || !(kind.is_dir() || kind.is_file())
            {
                return Err(wrong(&format!(
                    "запись {} не сходится",
                    piece.path.display()
                )));
            }
            // One bad byte in `config` and the repository does not open.
            if piece.path == Path::new("config") {
                let mut held = Vec::new();
                entry.read_to_end(&mut held)?;
                if held != fs::read(repo.join("config"))? {
                    return Err(wrong("в нём не тот config, что в хранилище"));
                }
            }
            let top = piece.path.components().next().map(Component::as_os_str);
            if kind.is_file() && top.is_some_and(|top| NAMED_BY_CONTENT.iter().any(|n| top == *n)) {
                let mut hash = Sha256::new();
                feed(&mut entry, &mut hash)?;
                let name = piece.path.file_name().and_then(|name| name.to_str());
                if name != Some(hex(hash.finalize()).as_str()) {
                    return Err(wrong(&format!(
                        "содержимое {} не сходится со своим именем",
                        piece.path.display()
                    )));
                }
            }
            done = (done.0 + size.unwrap_or(0), done.1 + 1);
            meter.tick(progress, done);
        }
        if expected.next().is_some() {
            return Err(wrong("в нём не всё хранилище"));
        }
    }
    let mut rest = archive.into_inner();
    io::copy(&mut rest, &mut io::sink())?;
    let (sha256, read) = rest.sum();
    if read != size {
        return Err(wrong("файл изменился при проверке"));
    }
    Ok((sha256, size))
}

/// A path that stays inside the folder it is unpacked into: relative and made of names alone.
fn plain(path: &Path) -> bool {
    let named = |part: Component| matches!(part, Component::Normal(_));
    path.components().next().is_some() && path.components().all(named)
}
fn folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}
/// Unpacks the file into the empty folder `repo`: the manifest is read and returned, not
/// written. Only plain files and folders inside `repo` are taken, and an entry of any other
/// kind or place refuses the file before it is written. `opened` is asked once, after the
/// repository's key files and before its data.
pub(super) fn unpack(
    file: &Path,
    repo: &Path,
    opened: &mut dyn FnMut(&mut (dyn Write + Send)) -> io::Result<()>,
    progress: &mut (dyn Write + Send),
) -> io::Result<Manifest> {
    let size = fs::metadata(file)?.len();
    let mut archive = Archive::new(open(file)?);
    let mut entries = archive.entries()?;
    let manifest = read(entries.next(), file)?;
    let mut meter = Meter::start(progress, ("unpack", "file"), (Some(size), None));
    let (mut asked, mut done) = (false, (0, 0));
    for entry in entries {
        halted()?;
        if done.1 >= ENTRIES {
            return Err(io::Error::other(format!(
                "В файле выгрузки больше {ENTRIES} записей: такой файл не разворачивается."
            )));
        }
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let named = shown(&path.to_string_lossy());
        let kind = entry.header().entry_type();
        if !kind.is_dir() && !kind.is_file() {
            return Err(io::Error::other(format!(
                "В файле выгрузки есть запись {named} другого рода: разворачиваются только \
                 обычные файлы и папки."
            )));
        }
        if !plain(&path) {
            return Err(io::Error::other(format!(
                "В файле выгрузки есть запись {named} вне своей папки: такой файл не \
                 разворачивается."
            )));
        }
        let top = path.components().next().map(Component::as_os_str);
        if !asked && !top.is_some_and(|top| top == "config" || top == "keys") {
            opened(progress)?;
            asked = true;
        }
        let target = repo.join(&path);
        if kind.is_dir() {
            folder(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                folder(parent)?;
            }
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            done.0 += io::copy(&mut entry, &mut options.open(&target)?)?;
        }
        done.1 += 1;
        meter.tick(progress, done);
    }
    if !asked {
        opened(progress)?;
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_relative_path_of_names_is_unpacked() {
        for good in ["config", "data/0f/0fab", "keys/"] {
            assert!(plain(Path::new(good)), "{good}");
        }
        for bad in [
            "",
            "/etc/x",
            "../x",
            "data/../../x",
            "./config",
            "data/./x/..",
        ] {
            assert!(!plain(Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn the_repository_is_packed_keys_first_and_data_last() {
        let repo = tempfile::tempdir().unwrap();
        for file in [
            "data/0f/0fab",
            "index/aa",
            "keys/k",
            "snapshots/s",
            "config",
        ] {
            let path = repo.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        fs::create_dir(repo.path().join("locks")).unwrap();
        let order = pieces(repo.path()).unwrap();
        let order: Vec<_> = order.iter().map(|p| p.path.to_str().unwrap()).collect();
        assert_eq!(
            order,
            [
                "config",
                "keys",
                "keys/k",
                "snapshots",
                "snapshots/s",
                "index",
                "index/aa",
                "locks",
                "data",
                "data/0f",
                "data/0f/0fab"
            ]
        );
    }

    #[test]
    fn a_byte_changed_inside_a_pack_fails_the_check() {
        let folder = tempfile::tempdir().unwrap();
        let (repo, file) = (folder.path().join("repo"), folder.path().join("export.tar"));
        let named = |top: &str, content: &[u8]| {
            let name = hex(Sha256::digest(content));
            let path = repo.join(top).join(&name[..2]).join(&name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        };
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join("config"), "config").unwrap();
        named("data", &[7u8; 4096]);
        named("keys", b"key");
        let pieces = pieces(&repo).unwrap();
        let manifest = br#"{"format":1}"#;
        pack(&repo, &pieces, (manifest, 1), &file, &mut Vec::new()).unwrap();
        let (sha, size) = check(&file, &repo, &pieces, manifest, &mut Vec::new()).unwrap();
        assert_eq!(size, fs::metadata(&file).unwrap().len());
        assert_eq!(sha, hex(Sha256::digest(fs::read(&file).unwrap())));

        // The pack's size is as before, its content is not.
        let mut bytes = fs::read(&file).unwrap();
        let at = bytes.windows(4).position(|run| run == [7u8; 4]).unwrap() + 100;
        bytes[at] ^= 0xff;
        fs::write(&file, &bytes).unwrap();
        let failed = check(&file, &repo, &pieces, manifest, &mut Vec::new());
        let failed = failed.unwrap_err().to_string();
        assert!(failed.contains("не сходится со своим именем"), "{failed}");

        // `config` is named by nothing: it is compared with the repository's own.
        let mut bytes = fs::read(&file).unwrap();
        let header = bytes.windows(6).position(|run| run == b"config").unwrap();
        let content = bytes[header + 512..]
            .windows(6)
            .position(|run| run == b"config");
        let at = content.unwrap() + header + 512;
        bytes[at] ^= 0x20;
        fs::write(&file, &bytes).unwrap();
        let failed = check(&file, &repo, &pieces, manifest, &mut Vec::new());
        let failed = failed.unwrap_err().to_string();
        assert!(failed.contains("не тот config"), "{failed}");
    }
}
