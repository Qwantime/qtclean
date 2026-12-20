pub mod backup;
mod cargo;
mod dependencies;
mod npm;
mod webpack;

use crate::{
    disk,
    model::{CleanupKind, digest, now},
};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const BATCH: usize = 24;
#[derive(Serialize)]
pub struct Entry {
    path: PathBuf,
    bytes: u64,
    stamp: String,
}
impl Entry {
    fn selection_token(&self, kind: CleanupKind, root: &Path, days: u16) -> String {
        digest(
            &serde_json::to_vec(&("item", kind, root, days, self))
                .expect("serializable cache item"),
        )
    }
}
#[derive(Serialize)]
pub struct Choice {
    title: Option<String>,
    reason: Option<String>,
    path: PathBuf,
    bytes: u64,
    token: String,
    assessment: crate::timeline::Assessment,
    size_known: bool,
}
impl Choice {
    fn new(entry: Entry, kind: CleanupKind, root: &Path, days: u16) -> Self {
        let token = entry.selection_token(kind, root, days);
        Self {
            assessment: crate::timeline::Assessment::new(
                crate::timeline::Status::Review,
                crate::timeline::changed(&entry.path),
                "Дата изменения объекта кэша.",
            ),
            size_known: true,
            title: None,
            reason: None,
            path: entry.path,
            bytes: entry.bytes,
            token,
        }
    }
}
struct Generation {
    path: PathBuf,
    note: crate::timeline::Assessment,
    entry: Option<Entry>,
    eligible: bool,
}
impl Generation {
    fn choice(self, kind: CleanupKind, root: &Path, days: u16) -> Choice {
        let known = self.entry.is_some();
        let bytes = self.entry.as_ref().map_or(0, |e| e.bytes);
        let token = self
            .entry
            .as_ref()
            .filter(|_| self.eligible)
            .map(|e| e.selection_token(kind, root, days));
        let reason = if token.is_some() {
            None
        } else if self.note.state == crate::timeline::Status::Superseded {
            Some(format!("Изменения новее выбранного порога в {days} дн."))
        } else {
            Some(self.note.reason.into())
        };
        Choice {
            title: None,
            reason,
            path: self.path,
            bytes,
            token: token.unwrap_or_default(),
            assessment: self.note,
            size_known: known,
        }
    }
}
#[derive(Serialize)]
pub struct Plan {
    schema: u8,
    kind: CleanupKind,
    root: PathBuf,
    days: u16,
    entries: Vec<Entry>,
    token: String,
}
#[derive(Serialize)]
pub struct Outcome {
    moved: Vec<Transfer>,
    stopped: Option<String>,
}

// Moving to the Trash is implemented for macOS. Elsewhere only tests build a receipt.
#[cfg(any(target_os = "macos", test))]
impl Outcome {
    pub(crate) fn single(source: PathBuf, trash: Option<PathBuf>) -> Self {
        Self {
            moved: vec![Transfer { source, trash }],
            stopped: None,
        }
    }
}
impl Outcome {
    /// The receipts of what moved, for an operation that keeps one list of all its moves.
    pub(crate) fn into_moved(self) -> Vec<Transfer> {
        self.moved
    }
}
#[derive(Serialize)]
pub(crate) struct Transfer {
    source: PathBuf,
    trash: Option<PathBuf>,
}
impl Transfer {
    /// The receipt of one move: where the object was, and where the Trash put it.
    pub(crate) fn new(source: PathBuf, trash: Option<PathBuf>) -> Self {
        Self { source, trash }
    }
}

#[cfg(all(test, target_os = "macos"))]
thread_local! {
    /// The unit test running on this thread asked for the owner's Finder Trash by its name.
    static REAL_TRASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// A unit test that means to move something into the owner's Finder Trash names itself here.
/// Every other test is refused the real Trash, so that none reaches it by accident: tests keep
/// a Trash of their own.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn real_trash(test: &str) {
    let thread = std::thread::current();
    let named = thread.name().is_some_and(|name| name.ends_with(test));
    assert!(named, "{test} is not the test running on this thread");
    REAL_TRASH.with(|asked| asked.set(true));
}

#[cfg(target_os = "macos")]
pub(crate) fn mac_trash(p: &Path) -> io::Result<Option<PathBuf>> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    #[cfg(test)]
    if !REAL_TRASH.with(std::cell::Cell::get) {
        return Err(io::Error::other(format!(
            "Тест не просил настоящую Корзину, {} остаётся на месте.",
            p.display()
        )));
    }
    let name = NSString::from_str(
        p.to_str()
            .ok_or_else(|| io::Error::other("путь не представим в UTF-8"))?,
    );
    let mut dest = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&NSURL::fileURLWithPath(&name), Some(&mut dest))
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    Ok(dest
        .and_then(|url| url.path())
        .map(|s| PathBuf::from(s.to_string())))
}

pub(crate) fn metadata_stamp(path: &Path) -> io::Result<String> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!(
            "{}:{}:{}:{}:{}:{}:{}",
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec()
        ))
    }
    #[cfg(not(unix))]
    {
        Ok(format!("{}:{:?}", m.len(), m.modified()?))
    }
}
fn old(path: &Path, cutoff: u64) -> bool {
    fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|d| d.as_secs() < cutoff)
}
fn modified(path: &Path) -> Option<std::time::SystemTime> {
    fs::symlink_metadata(path).ok()?.modified().ok()
}
fn regular(path: &Path) -> io::Result<()> {
    if disk::physical(path) && disk::real_file(path) {
        Ok(())
    } else {
        Err(io::Error::other("файл изменился или является ссылкой"))
    }
}
impl Plan {
    pub fn generations(kind: CleanupKind, root: &Path, days: u16) -> io::Result<Vec<Choice>> {
        if !(1..=3650).contains(&days) || !disk::physical(root) || disk::preserved(root) {
            return Err(io::Error::other(
                "Недоступная папка сборки или неверный порог возраста.",
            ));
        }
        let cutoff = now().saturating_sub(u64::from(days) * 86400);
        match kind {
            CleanupKind::Cargo => cargo::generations(root, cutoff, days),
            CleanupKind::Webpack => webpack::generations(root, cutoff, days),
            _ => Err(io::Error::other(
                "Поколения поддерживаются для Cargo и webpack.",
            )),
        }
    }
    fn candidates(
        home: &Path,
        kind: CleanupKind,
        root: &Path,
        days: u16,
    ) -> io::Result<Vec<Entry>> {
        if !(1..=3650).contains(&days)
            || disk::preserved(root)
            || !disk::physical(root)
            || !root.is_dir()
        {
            return Err(io::Error::other(
                "проверьте путь к исходной папке и возраст от 1 до 3650 дней",
            ));
        }
        let cutoff = now().saturating_sub(u64::from(days) * 86400);
        let mut entries = match kind {
            CleanupKind::Npm => npm::candidates(home, root, cutoff)?,
            CleanupKind::Dependency => {
                return Err(io::Error::other("выберите конкретный установленный пакет"));
            }
            CleanupKind::Webpack => webpack::candidates(root, cutoff)?,
            CleanupKind::Cargo => cargo::candidates(root, cutoff)?,
        };
        entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        Ok(entries)
    }
    /// The listing only reads metadata. Content hashes are verified for the selected npm object before recycling.
    pub fn list(home: &Path, kind: CleanupKind, root: &Path, days: u16) -> io::Result<Vec<Choice>> {
        Self::choices(home, kind, root, days, false)
    }
    pub fn choices(
        home: &Path,
        kind: CleanupKind,
        root: &Path,
        days: u16,
        eligible_only: bool,
    ) -> io::Result<Vec<Choice>> {
        if kind == CleanupKind::Dependency {
            return dependencies::choices(home, root, days, eligible_only);
        }
        Ok(Self::candidates(home, kind, root, days)?
            .into_iter()
            .map(|e| Choice::new(e, kind, root, days))
            .collect())
    }
    pub fn one(
        home: &Path,
        kind: CleanupKind,
        root: &Path,
        days: u16,
        path: &Path,
        token: &str,
    ) -> io::Result<Outcome> {
        if kind == CleanupKind::Dependency {
            return dependencies::recycle(home, root, days, path, token);
        }
        let entry = Self::candidates(home, kind, root, days)?
            .into_iter()
            .find(|e| e.path == path)
            .ok_or_else(|| {
                io::Error::other("объект изменился или больше не подходит для очистки")
            })?;
        if entry.selection_token(kind, root, days) != token {
            return Err(io::Error::other("объект изменился после выбора"));
        }
        #[cfg(target_os = "macos")]
        {
            let plan = Self {
                schema: 1,
                kind,
                root: root.into(),
                days,
                entries: vec![entry],
                token: token.into(),
            };
            plan.execute(token, mac_trash)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(io::Error::other("перемещение доступно на macOS"))
        }
    }
    pub fn prepare(home: &Path, kind: CleanupKind, root: &Path, days: u16) -> io::Result<Self> {
        let mut entries = Self::candidates(home, kind, root, days)?;
        entries.truncate(BATCH);
        if kind == CleanupKind::Npm {
            for e in &entries {
                npm::verify(root, &e.path)?;
            }
        }
        let token = digest(&serde_json::to_vec(&(1, kind, root, days, &entries))?);
        Ok(Self {
            schema: 1,
            kind,
            root: root.into(),
            days,
            entries,
            token,
        })
    }
    pub fn apply(
        home: &Path,
        kind: CleanupKind,
        root: &Path,
        days: u16,
        confirm: &str,
    ) -> io::Result<Outcome> {
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (home, kind, root, days, confirm);
            Err(io::Error::other(
                "для этой платформы пока доступна только инвентаризация",
            ))
        }
        #[cfg(target_os = "macos")]
        {
            let plan = Self::prepare(home, kind, root, days)?;
            plan.execute(confirm, mac_trash)
        }
    }
    #[cfg(any(target_os = "macos", test))]
    fn execute(
        &self,
        confirm: &str,
        mut recycle: impl FnMut(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<Outcome> {
        if self.token != confirm || self.entries.is_empty() {
            return Err(io::Error::other(
                "план пуст или изменился. Обновите предварительный просмотр",
            ));
        }
        // Hold the same profile lock as Cargo until all selected sessions have been moved.
        let _locks = if self.kind == CleanupKind::Cargo {
            cargo::locks(&self.root, &self.entries)?
        } else {
            Vec::new()
        };
        if self.kind == CleanupKind::Cargo {
            let current = cargo::candidates(
                &self.root,
                now().saturating_sub(u64::from(self.days) * 86400),
            )?;
            if self.entries.iter().any(|e| {
                !current
                    .iter()
                    .any(|c| c.path == e.path && c.stamp == e.stamp)
            }) {
                return Err(io::Error::other("состав сборочного кэша изменился"));
            }
        }
        let selected: Vec<_> = self.entries.iter().map(|e| e.path.as_path()).collect();
        crate::docker::check_mounts(&selected)?;
        let activity = crate::host::Activity::observe()?;
        let mut result = Outcome {
            moved: vec![],
            stopped: None,
        };
        for entry in &self.entries {
            let mut one = || -> io::Result<Option<PathBuf>> {
                if !disk::physical(&entry.path) || activity.uses(&entry.path) {
                    return Err(io::Error::other("путь изменился или занят процессом"));
                }
                let stamp = match self.kind {
                    CleanupKind::Npm => {
                        npm::verify(&self.root, &entry.path)?;
                        metadata_stamp(&entry.path)?
                    }
                    CleanupKind::Dependency => {
                        return Err(io::Error::other("нужен отдельный выбор пакета"));
                    }
                    CleanupKind::Webpack => webpack::recheck(&entry.path)?,
                    CleanupKind::Cargo => cargo::session(&entry.path)?.stamp,
                };
                if stamp != entry.stamp {
                    return Err(io::Error::other("содержимое изменилось после просмотра"));
                }
                recycle(&entry.path)
            };
            match one() {
                Ok(trash) => result.moved.push(Transfer {
                    source: entry.path.clone(),
                    trash,
                }),
                Err(e) => {
                    result.stopped = Some(format!("{} — {e}", entry.path.display()));
                    break;
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha512};
    #[cfg(unix)]
    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir
            .path()
            .canonicalize()
            .unwrap()
            .join(".npm/_cacache/content-v2/sha512");
        let key = crate::model::hex(Sha512::digest(b"sample"));
        let bucket = root.join(&key[..2]).join(&key[2..4]);
        fs::create_dir_all(&bucket).unwrap();
        let file = bucket.join(&key[4..]);
        fs::write(&file, b"sample").unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(86400))
            .unwrap();
        (dir, root, file)
    }
    #[test]
    #[cfg(unix)]
    fn explicit_consent_and_changed_content() {
        let (dir, root, file) = fixture();
        let home = dir.path().canonicalize().unwrap();
        let p = Plan::prepare(&home, CleanupKind::Npm, &root, 1).unwrap();
        assert_eq!(p.entries.len(), 1);
        assert!(p.execute("wrong", |_| panic!()).is_err());
        fs::write(&file, b"edited").unwrap();
        assert!(Plan::apply(&home, CleanupKind::Npm, &root, 1, &p.token).is_err());
        assert!(file.exists());
    }
    #[test]
    #[cfg(target_os = "macos")]
    fn exact_batch_and_retry() {
        let (dir, root, file) = fixture();
        let home = dir.path().canonicalize().unwrap();
        let p = Plan::prepare(&home, CleanupKind::Npm, &root, 1).unwrap();
        let dest = home.join("fixture-recycle");
        let outcome = p
            .execute(&p.token, |item| {
                fs::rename(item, &dest)?;
                Ok(Some(dest.clone()))
            })
            .unwrap();
        assert_eq!(outcome.moved.len(), 1);
        assert_eq!(outcome.moved[0].source, file);
        assert_eq!(fs::read(dest).unwrap(), b"sample");
        assert!(Plan::apply(&home, CleanupKind::Npm, &root, 1, &p.token).is_err());
    }
    #[test]
    #[cfg(target_os = "macos")]
    fn an_open_cache_object_is_retained() {
        let (dir, root, file) = fixture();
        let home = dir.path().canonicalize().unwrap();
        let plan = Plan::prepare(&home, CleanupKind::Npm, &root, 1).unwrap();
        // Another program holds the object open. The engine and what it starts are not a use,
        // so the holder is started by a shell that leaves it behind.
        let started = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 30 < \"$0\" > /dev/null 2>&1 & echo $!"])
            .arg(&file)
            .output()
            .unwrap();
        let holder: i32 = String::from_utf8(started.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let result = plan.execute(&plan.token, |_| panic!("open file reached recycler"));
        unsafe { libc::kill(holder, libc::SIGKILL) };
        let result = result.unwrap();
        assert!(result.moved.is_empty());
        assert!(result.stopped.is_some());
        assert!(file.exists());
    }
}

/// No unit test reaches the owner's Finder Trash by accident.
#[cfg(all(test, target_os = "macos"))]
mod trash_guard {
    use super::*;

    #[test]
    fn a_unit_test_is_refused_the_real_trash_unless_it_named_itself() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("kept");
        fs::write(&file, "kept").unwrap();
        let refused = mac_trash(&file).unwrap_err().to_string();
        assert!(
            refused.starts_with("Тест не просил настоящую Корзину"),
            "{refused}"
        );
        assert!(file.is_file());
    }

    #[test]
    #[should_panic(expected = "is not the test running on this thread")]
    fn a_test_cannot_ask_for_the_real_trash_in_another_test_s_name() {
        real_trash("some_other_test");
    }
}
