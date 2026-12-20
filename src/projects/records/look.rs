//! Whether a record's file still lies where it was written, asked so that a disk that does not
//! answer, such as a network volume that is gone, holds up nothing: the look runs on a thread
//! of its own and is waited for a moment, and a file whose look has not answered is not looked
//! at again until it does. A process that lives long keeps one stuck look per file at most.

use crate::disk;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

/// How long a look is waited for.
pub(super) const WAIT: Duration = Duration::from_secs(1);

/// Files whose look has not answered yet.
static PENDING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// `Some(true)` when the file is there, `Some(false)` when it is not, `None` when its disk did
/// not answer within `wait` or a look at it has not answered since.
pub(super) fn present(file: &Path, wait: Duration) -> Option<bool> {
    let pending = || PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    if !pending().insert(file.to_path_buf()) {
        return None;
    }
    let (tell, told) = mpsc::channel();
    let path = file.to_path_buf();
    // A look stuck on a dead volume keeps this thread until the system gives up.
    thread::spawn(move || {
        let present = disk::real_file(&path);
        pending().remove(&path);
        let _ = tell.send(present);
    });
    told.recv_timeout(wait).ok()
}

/// For a test: the look at this file hangs, as on a disk that does not answer, or answers
/// again.
#[cfg(test)]
pub(crate) fn hang(file: &Path, hangs: bool) {
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    match hangs {
        true => pending.insert(file.to_path_buf()),
        false => pending.remove(file),
    };
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_file_whose_look_has_not_answered_is_not_looked_at_again() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("harbor.md");
        assert_eq!(present(&file, WAIT), Some(false));
        std::fs::write(&file, "# harbor").unwrap();
        assert_eq!(present(&file, WAIT), Some(true));
        // A look that is still out, as on a disk that does not answer.
        let stuck = temp.path().join("stuck.md");
        hang(&stuck, true);
        std::fs::write(&stuck, "# stuck").unwrap();
        assert_eq!(present(&stuck, WAIT), None);
        hang(&stuck, false);
        assert_eq!(present(&stuck, WAIT), Some(true));
    }
}
