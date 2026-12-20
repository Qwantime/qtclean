//! What a run of an export or an import keeps around its result: a hidden work folder marked
//! with the id of the computer that made it, the room the next step needs, and the claim of the final
//! names. A work folder that a killed run of this computer left behind goes with the next run
//! into the same folder; one of another computer, or of a run still at work, stays.

use super::packing::Meter;
use crate::{disk, projects::sheet::size};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The file in a work folder that holds the id of the computer which made it.
const MARK: &str = "machine";

/// What tells this computer from every other: its hardware id, which two Macs never share
/// even when they share a name. Empty where it cannot be read, and no folder is then taken
/// for this computer's.
fn machine() -> String {
    #[cfg(target_os = "macos")]
    {
        let mut id = [0u8; 16];
        let wait = libc::timespec {
            tv_sec: 2,
            tv_nsec: 0,
        };
        // SAFETY: the id buffer is the 16 bytes the call fills, and the wait lives through it.
        if unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } == 0 && id != [0; 16] {
            return crate::model::hex(id);
        }
        String::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let id = fs::read_to_string("/etc/machine-id").unwrap_or_default();
        id.trim().to_owned()
    }
}
/// Whether a process with this number runs. Where that cannot be asked, it is taken to run.
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return true;
        };
        // SAFETY: signal 0 only asks whether the process exists; nothing is sent.
        let answer = unsafe { libc::kill(pid, 0) };
        answer == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// A hidden folder of one run beside where its result goes. It goes with all it holds when
/// the run ends, whichever way it ends.
pub(super) struct Work(PathBuf);
impl Work {
    pub(super) fn create(beside: &Path, what: &str) -> io::Result<Self> {
        let path = beside.join(format!(".qtclean-{what}-{}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                io::Error::other(format!("Папка {} недоступна для записи.", beside.display()))
            }
            _ => io::Error::other(format!(
                "В папке {} не создать рабочую папку: {e}",
                beside.display()
            )),
        })?;
        let work = Self(path);
        fs::write(work.0.join(MARK), machine())?;
        Ok(work)
    }
    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Removes the work folders of `what` in `beside` that runs of this computer left when they
/// were killed: those whose process is gone. Each removal is told as a progress line and
/// returned as a warning.
pub(super) fn tidy(beside: &Path, what: &str, progress: &mut (dyn Write + Send)) -> Vec<String> {
    let (mut said, here, prefix) = (Vec::new(), machine(), format!(".qtclean-{what}-"));
    let Ok(entries) = fs::read_dir(beside) else {
        return said;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let pid = name.to_str().and_then(|name| name.strip_prefix(&prefix));
        let Some(pid) = pid.and_then(|pid| pid.parse::<u32>().ok()) else {
            continue;
        };
        let path = entry.path();
        let ours = fs::read_to_string(path.join(MARK)).is_ok_and(|made| made == here);
        let gone = pid == std::process::id() || !alive(pid);
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) || here.is_empty() || !ours || !gone {
            continue;
        }
        Meter::start(
            progress,
            ("tidy", &path.display().to_string()),
            (None, None),
        );
        said.push(match fs::remove_dir_all(&path) {
            Ok(()) => format!(
                "Удалена рабочая папка прерванного запуска: {}.",
                path.display()
            ),
            Err(e) => format!(
                "Рабочая папка прерванного запуска {} не удалилась: {e}. Удалите её сами.",
                path.display()
            ),
        });
    }
    said
}

/// The free bytes of the volume that holds `folder`, where they can be read. A test lowers
/// the reading with `QTCLEAN_EXPORT_ROOM`: that can make a run more careful, never let it
/// write past the real free space.
fn room(folder: &Path) -> Option<u64> {
    let real = disk::volume(folder).map(|(_, free)| free);
    let told = std::env::var("QTCLEAN_EXPORT_ROOM").ok();
    let told = told.and_then(|bytes| bytes.parse::<u64>().ok());
    match (real, told) {
        (Some(real), Some(told)) => Some(real.min(told)),
        (real, told) => real.or(told),
    }
}
/// Refuses when the folder has less room than the next step needs, and says how much is
/// missing. `unknown` names what the need leaves out because its size is not known.
pub(super) fn fits(folder: &Path, need: u64, unknown: &[String]) -> io::Result<()> {
    match room(folder) {
        Some(free) if free < need => {
            let mut said = format!(
                "В папке {} не хватает места: нужно около {}, свободно {}. Недостаёт {}.",
                folder.display(),
                size(need),
                size(free),
                size(need - free)
            );
            if !unknown.is_empty() {
                said += &format!(
                    " Размер томов {} Docker не назвал, и в эту оценку они не вошли.",
                    unknown.join(", ")
                );
            }
            Err(io::Error::other(said))
        }
        _ => Ok(()),
    }
}

/// Moves `from` to `to` unless something is there already: `false` then, and nothing moved.
/// Where the file system cannot move so, the place is looked at first.
pub(super) fn claim(from: &Path, to: &Path) -> io::Result<bool> {
    #[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let text =
            |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
        let (source, target) = (text(from)?, text(to)?);
        // SAFETY: both paths are valid C strings that live through the call.
        #[cfg(target_os = "macos")]
        let done = unsafe { libc::renamex_np(source.as_ptr(), target.as_ptr(), libc::RENAME_EXCL) };
        #[cfg(target_os = "linux")]
        let done = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                source.as_ptr(),
                libc::AT_FDCWD,
                target.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if done == 0 {
            return Ok(true);
        }
        let failure = io::Error::last_os_error();
        let unsupported = [libc::ENOTSUP, libc::EINVAL, libc::ENOSYS];
        match failure.raw_os_error() {
            Some(libc::EEXIST) => return Ok(false),
            Some(code) if unsupported.contains(&code) => {}
            _ => return Err(failure),
        }
    }
    if fs::symlink_metadata(to).is_ok() {
        return Ok(false);
    }
    fs::rename(from, to)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_needed_and_missing_is_told_with_what_could_not_be_weighed() {
        let folder = tempfile::tempdir().unwrap();
        assert!(fits(folder.path(), 0, &[]).is_ok());
        if room(folder.path()).is_some() {
            let unknown = ["atlas_pg".to_owned()];
            let refusal = fits(folder.path(), u64::MAX, &unknown)
                .unwrap_err()
                .to_string();
            assert!(refusal.contains("Недостаёт"), "{refusal}");
            assert!(
                refusal.contains("Размер томов atlas_pg Docker не назвал"),
                "{refusal}"
            );
        }
    }

    #[test]
    fn a_name_that_is_taken_is_never_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            folder.path().join("a"),
            folder.path().join("b"),
            folder.path().join("c"),
        );
        fs::write(&a, "first").unwrap();
        fs::write(&b, "second").unwrap();
        assert!(!claim(&a, &b).unwrap());
        assert_eq!(fs::read_to_string(&b).unwrap(), "second");
        assert!(a.exists());
        assert!(claim(&a, &c).unwrap());
        assert_eq!(fs::read_to_string(&c).unwrap(), "first");
        assert!(!a.exists());
    }

    #[test]
    fn only_a_work_folder_of_this_computer_whose_run_is_gone_is_removed() {
        let folder = tempfile::tempdir().unwrap();
        let beside = folder.path();
        // No process ever has these numbers: they lie past every system's limit.
        let (dead, other) = (2_000_000_000u32, 2_000_000_001u32);
        let made = |pid: u32, by: Option<&str>| {
            let path = beside.join(format!(".qtclean-export-{pid}"));
            fs::create_dir_all(path.join("repo")).unwrap();
            if let Some(by) = by {
                fs::write(path.join(MARK), by).unwrap();
            }
            path
        };
        let here = machine();
        let left = made(dead, Some(&here));
        let foreign = made(other, Some("another-mac"));
        let unmarked = made(dead + 2, None);
        // The process that started this test runs; this very process makes the next folder,
        // so a folder under its own number is left over from before.
        let parent = u32::try_from(unsafe { libc::getppid() }).unwrap();
        let (busy, own) = (
            made(parent, Some(&here)),
            made(std::process::id(), Some(&here)),
        );
        let mut progress = Vec::new();
        let said = tidy(beside, "export", &mut progress);
        assert!(!left.exists() && foreign.exists() && unmarked.exists());
        assert!(busy.exists() && !own.exists());
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(
            String::from_utf8(progress)
                .unwrap()
                .contains("\"progress\":\"tidy\"")
        );
        let import = made(dead, Some(&here));
        assert!(tidy(beside, "import", &mut Vec::new()).is_empty() && import.exists());
    }
}
