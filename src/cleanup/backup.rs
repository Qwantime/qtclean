//! An owner may recycle an extra archive only while an independent, identical sibling survives.
use super::{Outcome, metadata_stamp};
use crate::{
    disk, host,
    model::{digest, feed, hex},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

const ENTRIES: usize = 4096;
const HASH_BUDGET: u64 = 768 * 1024 * 1024;

#[derive(Serialize)]
pub struct BackupInventory {
    files: Vec<BackupFile>,
    references: Vec<PathBuf>,
    partial: bool,
    hashes_limited: bool,
}
#[derive(Serialize)]
struct BackupFile {
    relative: PathBuf,
    bytes: u64,
    modified: u64,
    fingerprint: String,
    role: &'static str,
    duplicate: Option<CopyProof>,
    assessment: crate::timeline::Assessment,
}
#[derive(Serialize)]
struct CopyProof {
    retained: PathBuf,
    token: Option<String>,
}

fn invalid() -> io::Error {
    io::Error::other("Копия или сохраняемый файл изменились. Откройте состав папки заново.")
}
fn root_ok(root: &Path) -> bool {
    matches!(
        root.file_name().and_then(|p| p.to_str()),
        Some("backup" | "backups" | "local-backups")
    ) && disk::physical(root)
        && root.is_dir()
        && root.parent().is_some_and(|p| !disk::preserved(p))
}
fn role(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if name.ends_with(".sql") || name.ends_with(".sql.gz") || name.ends_with(".dump") {
        "Дамп базы"
    } else if name.contains("config") {
        "Конфигурация"
    } else if [".tgz", ".tar.gz", ".tar", ".zip", ".tar.zst", ".tar.bz2"]
        .iter()
        .any(|ext| name.ends_with(ext))
    {
        "Архив"
    } else {
        "Файл"
    }
}
fn archive_family(path: &Path) -> Option<&'static str> {
    let lower = path.file_name()?.to_str()?.to_lowercase();
    if lower.ends_with(".tgz") {
        return Some(".tar.gz");
    }
    [
        ".tar.gz", ".tar.zst", ".tar.bz2", ".tar", ".sql.gz", ".sql", ".dump", ".zip",
    ]
    .into_iter()
    .find(|ext| lower.ends_with(ext))
}
fn independent_file(path: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(invalid());
        }
    }
    if !m.is_file() || !disk::physical(path) {
        return Err(invalid());
    }
    Ok(m)
}
fn hash(path: &Path, fingerprint: &str, bytes: u64) -> io::Result<String> {
    use io::Read;
    independent_file(path)?;
    if digest(metadata_stamp(path)?.as_bytes()) != fingerprint {
        return Err(invalid());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut reader = options.open(path)?.take(bytes + 1);
    let mut sha = Sha256::new();
    if feed(&mut reader, &mut sha)? != bytes
        || digest(metadata_stamp(path)?.as_bytes()) != fingerprint
    {
        return Err(invalid());
    }
    Ok(hex(sha.finalize()))
}

fn tracked(root: &Path) -> Option<HashSet<PathBuf>> {
    let out = host::git(
        root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--cached",
            "-z",
            "--",
            ".",
        ],
    )
    .ok()?
    .output()
    .ok()?;
    Some(
        std::str::from_utf8(&out)
            .ok()?
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect(),
    )
}
fn references(root: &Path) -> Vec<PathBuf> {
    let Some(parent) = root.parent() else {
        return vec![];
    };
    let mut found = Vec::new();
    let directory = root.file_name().unwrap_or_default().to_string_lossy();
    let needle = format!("{directory}/");
    for e in fs::read_dir(parent)
        .into_iter()
        .flatten()
        .take(256)
        .flatten()
    {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name == "README.md"
            || name.ends_with(".sh")
            || name.starts_with("docker-compose")
            || name == "compose.yaml")
        {
            continue;
        }
        if disk::small_file(&p, 96 * 1024).is_ok_and(|b| {
            let text = String::from_utf8_lossy(&b);
            text.match_indices(&needle).any(|(at, _)| {
                text[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'))
            })
        }) {
            found.push(PathBuf::from(name.as_ref()));
        }
    }
    found.sort();
    found.truncate(12);
    found
}
fn proof(root: &Path, file: &BackupFile, retained: &BackupFile, sha: &str) -> io::Result<String> {
    Ok(digest(&serde_json::to_vec(&(
        "backup-copy-v1",
        root,
        &file.relative,
        &file.fingerprint,
        &retained.relative,
        &retained.fingerprint,
        sha,
    ))?))
}
impl BackupInventory {
    pub fn inspect(root: &Path) -> io::Result<Self> {
        if !root_ok(root) {
            return Err(io::Error::other(
                "Ожидалась исходная папка резервных копий.",
            ));
        }
        let mut result = Self {
            files: vec![],
            references: references(root),
            partial: false,
            hashes_limited: false,
        };
        let mut skipped = false;
        let walk = WalkDir::new(root)
            .follow_root_links(false)
            .same_file_system(true)
            .into_iter()
            .filter_entry(|e| {
                let visit = e.depth() == 0
                    || !e.file_type().is_dir()
                    || !disk::preserved(e.file_name().as_ref());
                skipped |= !visit;
                visit
            });
        for (i, entry) in walk.enumerate() {
            if i >= ENTRIES {
                result.partial = true;
                break;
            }
            let Ok(e) = entry else {
                result.partial = true;
                continue;
            };
            if !e.file_type().is_file() {
                continue;
            }
            let (Ok(m), Ok(stamp), Ok(relative)) = (
                e.metadata(),
                metadata_stamp(e.path()),
                e.path().strip_prefix(root),
            ) else {
                result.partial = true;
                continue;
            };
            if relative.to_str().is_none() {
                result.partial = true;
                continue;
            }
            result.files.push(BackupFile {
                relative: relative.into(),
                bytes: m.len(),
                role: role(relative),
                modified: m
                    .modified()
                    .ok()
                    .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs()),
                fingerprint: digest(stamp.as_bytes()),
                duplicate: None,
                assessment: crate::timeline::Assessment::new(
                    crate::timeline::Status::Review,
                    None,
                    "Уникальность и назначение требуют проверки.",
                ),
            });
        }
        result.partial |= skipped;
        result.find_copies(root)?;
        result.date_snapshots();
        result.files.sort_by(|a, b| {
            b.duplicate
                .is_some()
                .cmp(&a.duplicate.is_some())
                .then(b.bytes.cmp(&a.bytes))
                .then(a.relative.cmp(&b.relative))
        });
        Ok(result)
    }
    fn date_snapshots(&mut self) {
        use crate::timeline::{Assessment, Status::*};
        use chrono::NaiveDateTime;
        let series = |p: &Path| -> Option<(PathBuf, NaiveDateTime)> {
            let (stem, ext) = p.file_name()?.to_str()?.split_once('.')?;
            let (base, time) = stem.rsplit_once('_')?;
            let (name, date) = base.rsplit_once('_')?;
            if name.is_empty() || date.len() != 8 || time.len() != 6 {
                return None;
            }
            let when =
                NaiveDateTime::parse_from_str(&format!("{date}_{time}"), "%Y%m%d_%H%M%S").ok()?;
            Some((p.with_file_name(format!("{name}.{ext}")), when))
        };
        let mut latest = BTreeMap::new();
        for f in &self.files {
            if f.bytes > 0
                && let Some((key, t)) = series(&f.relative)
            {
                let last = latest.entry(key).or_insert(t);
                *last = (*last).max(t);
            }
        }
        for f in &mut self.files {
            let (status, why) = if f.duplicate.is_some() {
                (Superseded, "Есть другой экземпляр с тем же SHA-256.")
            } else if f.bytes == 0 {
                (Review, "Пустой файл. Для восстановления нужна проверка.")
            } else if let Some((key, t)) = series(&f.relative) {
                if !self.partial && latest.get(&key) == Some(&t) {
                    (
                        Current,
                        "Последний непустой снимок по дате в имени внутри этой серии.",
                    )
                } else {
                    (
                        Review,
                        "Исторический снимок. Может содержать уникальное состояние.",
                    )
                }
            } else {
                (Review, "Место файла в серии не подтверждено.")
            };
            f.assessment = Assessment::new(status, (f.modified > 0).then_some(f.modified), why);
        }
    }
    fn find_copies(&mut self, root: &Path) -> io::Result<()> {
        let mut groups = BTreeMap::new();
        for (i, file) in self.files.iter().enumerate() {
            if file.bytes > 0
                && let Some(family) = archive_family(&file.relative)
            {
                groups
                    .entry((
                        file.bytes,
                        file.relative.parent().map(Path::to_path_buf),
                        family,
                    ))
                    .or_insert_with(Vec::new)
                    .push(i);
            }
        }
        let tracked = if self.partial { None } else { tracked(root) };
        let mut remaining = HASH_BUDGET;
        for ((size, _, _), mut indices) in groups.into_iter().rev().filter(|(_, v)| v.len() > 1) {
            indices.sort_by(|a, b| self.files[*a].relative.cmp(&self.files[*b].relative));
            let mut keepers = HashMap::new();
            for i in indices {
                if remaining < size {
                    self.hashes_limited = true;
                    break;
                }
                remaining -= size;
                let file = &self.files[i];
                let Ok(sha) = hash(&root.join(&file.relative), &file.fingerprint, size) else {
                    self.hashes_limited = true;
                    continue;
                };
                if let Some(&keeper) = keepers.get(&sha) {
                    let retained = &self.files[keeper];
                    let token = if tracked
                        .as_ref()
                        .is_some_and(|paths| !paths.contains(&file.relative))
                    {
                        Some(proof(root, file, retained, &sha)?)
                    } else {
                        None
                    };
                    self.files[i].duplicate = Some(CopyProof {
                        retained: retained.relative.clone(),
                        token,
                    });
                } else {
                    keepers.insert(sha, i);
                }
            }
        }
        Ok(())
    }

    #[cfg(any(target_os = "macos", test))]
    fn execute(
        root: &Path,
        item: &Path,
        token: &str,
        recycler: impl FnOnce(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<Outcome> {
        // Only paths taken from this fresh manifest may enter the filesystem action.
        let current = Self::inspect(root)?;
        let file = current
            .files
            .iter()
            .find(|f| f.relative == item)
            .ok_or_else(invalid)?;
        let copy = file
            .duplicate
            .as_ref()
            .filter(|d| d.token.as_deref() == Some(token))
            .ok_or_else(invalid)?;
        let retained = current
            .files
            .iter()
            .find(|f| f.relative == copy.retained)
            .ok_or_else(invalid)?;
        let source = root.join(item);
        let keep = root.join(&copy.retained);
        crate::docker::check_mounts(&[&source, &keep])?;
        let activity = host::Activity::observe()?;
        if activity.uses(&source) || activity.uses(&keep) {
            return Err(io::Error::other("Один из файлов открыт другим процессом."));
        }
        if !tracked(root).is_some_and(|paths| !paths.contains(item)) {
            return Err(invalid());
        }
        for (path, row) in [(&source, file), (&keep, retained)] {
            independent_file(path)?;
            if digest(metadata_stamp(path)?.as_bytes()) != row.fingerprint {
                return Err(invalid());
            }
        }
        let trash = recycler(&source)?;
        Ok(Outcome {
            moved: vec![super::Transfer { source, trash }],
            stopped: None,
        })
    }
    pub fn recycle(root: &Path, item: &Path, token: &str) -> io::Result<Outcome> {
        #[cfg(target_os = "macos")]
        {
            Self::execute(root, item, token, super::mac_trash)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (root, item, token);
            Err(io::Error::other("Перемещение доступно на macOS."))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap();
        assert!(host::git(&project, &["init", "-q"]).unwrap().success());
        let root = project.join("backups");
        fs::create_dir(&root).unwrap();
        for (name, data) in [
            ("first.tgz", "sample"),
            ("second.tgz", "sample"),
            ("third.tgz", "unique"),
            ("empty.sql", ""),
            ("copy.tar.gz", "sample"),
            ("tracked.tgz", "sample"),
        ] {
            fs::write(root.join(name), data).unwrap();
        }
        assert!(
            host::git(&root, &["add", "-f", "--", "tracked.tgz"])
                .unwrap()
                .success()
        );
        fs::write(project.join("backup.sh"), "save backups/first.tgz").unwrap();
        (dir, root)
    }
    #[test]
    fn inventory_proves_content_and_preserves_one_canonical_copy() {
        let (_dir, root) = fixture();
        symlink(root.join("second.tgz"), root.join("link.tgz")).unwrap();
        fs::hard_link(root.join("third.tgz"), root.join("hardlink.tgz")).unwrap();
        let list = BackupInventory::inspect(&root).unwrap();
        assert!(list.references.contains(&"backup.sh".into()));
        assert!(
            list.files
                .iter()
                .all(|f| f.relative != Path::new("link.tgz"))
        );
        let eligible: Vec<_> = list
            .files
            .iter()
            .filter(|f| f.duplicate.as_ref().is_some_and(|d| d.token.is_some()))
            .collect();
        assert_eq!(eligible.len(), 2);
        for f in eligible {
            assert_eq!(
                f.duplicate.as_ref().unwrap().retained,
                Path::new("copy.tar.gz")
            );
        }
        let tracked = list
            .files
            .iter()
            .find(|f| f.relative == Path::new("tracked.tgz"))
            .unwrap();
        assert!(tracked.duplicate.as_ref().unwrap().token.is_none());
        assert!(BackupInventory::inspect(root.parent().unwrap()).is_err());
    }
    #[test]
    fn changing_or_replacing_the_keeper_invalidates_the_preview() {
        let (_dir, root) = fixture();
        let list = BackupInventory::inspect(&root).unwrap();
        let copy = list
            .files
            .iter()
            .find(|f| f.relative == Path::new("second.tgz"))
            .unwrap()
            .duplicate
            .as_ref()
            .unwrap();
        let token = copy.token.as_ref().unwrap();
        let keeper = root.join(&copy.retained);
        fs::write(&keeper, "edited").unwrap();
        assert!(
            BackupInventory::execute(&root, Path::new("second.tgz"), token, |_| panic!()).is_err()
        );
        fs::remove_file(&keeper).unwrap();
        symlink(root.join("second.tgz"), &keeper).unwrap();
        assert!(
            BackupInventory::execute(&root, Path::new("second.tgz"), token, |_| panic!()).is_err()
        );
        assert!(
            BackupInventory::execute(&root, Path::new("../first.tgz"), token, |_| panic!())
                .is_err()
        );
        assert_eq!(fs::read(root.join("second.tgz")).unwrap(), b"sample");
    }
    #[test]
    #[cfg(target_os = "macos")]
    fn only_selected_duplicate_reaches_recycler() {
        let (_dir, root) = fixture();
        let list = BackupInventory::inspect(&root).unwrap();
        let item = Path::new("second.tgz");
        let proof = list
            .files
            .iter()
            .find(|f| f.relative == item)
            .unwrap()
            .duplicate
            .as_ref()
            .unwrap();
        let token = proof.token.as_ref().unwrap();
        let holding = root.parent().unwrap().join("fixture-bin");
        let out = BackupInventory::execute(&root, item, token, |p| {
            assert_eq!(p, root.join(item));
            fs::rename(p, &holding)?;
            Ok(Some(holding.clone()))
        })
        .unwrap();
        assert_eq!(out.moved.len(), 1);
        assert_eq!(
            fs::read(root.join(&proof.retained)).unwrap(),
            fs::read(holding).unwrap()
        );
        assert!(BackupInventory::execute(&root, item, token, |_| panic!()).is_err());
    }
}
