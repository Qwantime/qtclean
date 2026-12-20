//! What keeps two QtClean operations on one store apart, the one writer of `shallow`, and the
//! repair of a boundary that a stopped restore left set aside.

use super::git::Repo;
use std::{
    fs::{self, TryLockError},
    io::{self, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// Where a restore keeps the whole `shallow` while it checks the store without its boundary.
pub(super) const ASIDE: &str = "shallow.qtclean";
const LOCK: &str = "qtclean-history.lock";

/// A look holds the lock shared for an instant; an operation waits this long for it.
const PATIENCE: Duration = Duration::from_secs(2);

/// While it lives no other QtClean operation works on this store. The lock is the system's:
/// it is lifted when the process ends, however it ends. The file stays, because removing it
/// would let a second operation lock a new file while the first still holds the old one.
pub(super) struct Lock {
    _file: Option<fs::File>,
}
impl Lock {
    /// Waits a moment for a look to let go, then refuses. A volume that cannot lock files at
    /// all is worked on without the lock.
    pub fn take(repo: &Repo) -> io::Result<Self> {
        let began = Instant::now();
        loop {
            match Self::attempt(repo)? {
                Some(lock) => return Ok(lock),
                None if began.elapsed() < PATIENCE => thread::sleep(Duration::from_millis(100)),
                None => {
                    return Err(io::Error::other(
                        "QtClean уже работает с этим хранилищем: дождитесь окончания.",
                    ));
                }
            }
        }
    }
    /// The lock, or `None` when somebody holds it now.
    pub fn attempt(repo: &Repo) -> io::Result<Option<Self>> {
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(repo.common.join(LOCK))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: Some(file) })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(_)) => Ok(Some(Self { _file: None })),
        }
    }
    /// An operation works on the store now. A look shares the lock and never keeps an
    /// operation out.
    pub fn busy(repo: &Repo) -> bool {
        let Ok(file) = fs::File::open(repo.common.join(LOCK)) else {
            return false;
        };
        matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
    }
}

/// Puts back the whole boundary that a restore set aside and did not finish with. The caller
/// holds the lock, so that restore is not running.
pub(super) fn put_back(common: &Path) -> io::Result<()> {
    match fs::rename(common.join(ASIDE), common.join("shallow")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Writes `shallow` as Git itself does: into `shallow.lock`, which no other Git may take
/// meanwhile, then renamed into place.
pub(super) fn draw(common: &Path, lines: &[String]) -> io::Result<()> {
    let lock = common.join("shallow.lock");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => io::Error::other(
                "Другая программа Git сейчас меняет границу истории (shallow.lock)",
            ),
            _ => e,
        })?;
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&lock, common.join("shallow")));
    if written.is_err() {
        let _ = fs::remove_file(&lock);
    }
    written
}

/// The lines of `shallow`; none when there is no such file.
pub(super) fn boundary(common: &Path) -> io::Result<Vec<String>> {
    match fs::read_to_string(common.join("shallow")) {
        Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}
