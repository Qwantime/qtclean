//! Deleting for good. Every folder is opened from the root one name at a time and never through
//! a link, and every entry is removed relative to the open folder that holds it: what an entry
//! is comes from `fstatat` without following it, so a link met anywhere is removed as a link
//! and never leads elsewhere.
use std::{
    ffi::{CStr, CString, OsStr, OsString},
    fs::{self, File},
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
};

/// An entry of a folder as a look saw it.
#[derive(Clone, Debug)]
pub(super) struct Seen {
    pub(super) name: OsString,
    pub(super) device: u64,
    pub(super) node: u64,
    /// When the entry itself last changed: a file added to a trashed folder changes it.
    pub(super) changed: (i64, i64),
    pub(super) bytes: u64,
}

/// What one removal did.
#[derive(Default, Debug)]
pub(super) struct Tally {
    /// Entries removed at any depth.
    pub(super) removed: u64,
    /// Entries that could not be removed.
    pub(super) stayed: u64,
    /// The first of those, with what the system said.
    pub(super) first: Option<(PathBuf, io::Error)>,
}
impl Tally {
    fn stay(&mut self, path: &Path, error: io::Error) {
        self.stayed += 1;
        if self.first.is_none() {
            self.first = Some((path.to_path_buf(), error));
        }
    }
}

/// What became of one entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Fate {
    Removed,
    /// It was gone already.
    Gone,
    /// Something in it stayed, and is counted in the tally.
    Stayed,
}

fn name(part: &OsStr) -> io::Result<CString> {
    CString::new(part.as_bytes()).map_err(|_| io::Error::other("имя с нулевым байтом"))
}
fn gone(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::ENOENT)
}

/// The folder of this name inside `dir`, when the name is a real folder and not a link.
fn open_in(dir: libc::c_int, name: &CStr) -> io::Result<File> {
    let flags =
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    let fd = unsafe { libc::openat(dir, name.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
}
/// What the entry is, without following it.
fn stat_in(dir: &File, name: &CStr) -> io::Result<libc::stat> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    if unsafe { libc::fstatat(dir.as_raw_fd(), name.as_ptr(), stat.as_mut_ptr(), flags) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { stat.assume_init() })
}
fn is_folder(stat: &libc::stat) -> bool {
    stat.st_mode & libc::S_IFMT == libc::S_IFDIR
}
/// The device and node as `std` reports them, whatever the width of `dev_t` on this system.
#[allow(clippy::unnecessary_cast)]
fn identity(stat: &libc::stat) -> (u64, u64) {
    (stat.st_dev as u64, stat.st_ino as u64)
}
fn unlink_in(dir: &File, name: &CStr, flags: libc::c_int) -> io::Result<()> {
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Opens an absolute folder one name at a time from the root, never through a link.
fn open_path(path: &Path) -> io::Result<File> {
    let mut dir = open_in(libc::AT_FDCWD, c"/")?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(part) => dir = open_in(dir.as_raw_fd(), &name(part)?)?,
            _ => return Err(io::Error::other("путь не в своём настоящем виде")),
        }
    }
    Ok(dir)
}

#[cfg(target_os = "macos")]
fn errno() -> *mut libc::c_int {
    unsafe { libc::__error() }
}
#[cfg(not(target_os = "macos"))]
fn errno() -> *mut libc::c_int {
    unsafe { libc::__errno_location() }
}

/// The names inside an open folder, without `.` and `..`. A listing that breaks off is an
/// error, so that nothing is left unnoticed.
fn names(dir: &File) -> io::Result<Vec<CString>> {
    let copy = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    let stream = unsafe { libc::fdopendir(copy) };
    if stream.is_null() {
        let error = io::Error::last_os_error();
        unsafe { libc::close(copy) };
        return Err(error);
    }
    let mut found = Vec::new();
    let result = loop {
        unsafe { *errno() = 0 };
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            let code = unsafe { *errno() };
            break if code == 0 {
                Ok(found)
            } else {
                Err(io::Error::from_raw_os_error(code))
            };
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if name != c"." && name != c".." {
            found.push(name.to_owned());
        }
    };
    unsafe { libc::closedir(stream) };
    result
}

/// Removes everything inside an open folder and leaves the folder.
fn clear(dir: &File, at: &Path, device: u64, tally: &mut Tally) {
    let names = match names(dir) {
        Ok(names) => names,
        Err(error) => return tally.stay(at, error),
    };
    for name in names {
        let path = at.join(OsStr::from_bytes(name.to_bytes()));
        if let Err(error) = remove_in(dir, &name, &path, device, None, tally) {
            tally.stay(&path, error);
        }
    }
}

/// Removes one entry of an open folder; a folder is emptied first. A socket, a pipe or a device
/// is unlinked like a file. A folder that keeps something stays. With `expect`, an entry that is
/// no longer that file is left alone as gone.
fn remove_in(
    dir: &File,
    name: &CStr,
    path: &Path,
    device: u64,
    expect: Option<(u64, u64)>,
    tally: &mut Tally,
) -> io::Result<Fate> {
    let stat = match stat_in(dir, name) {
        Err(error) if gone(&error) => return Ok(Fate::Gone),
        stat => stat?,
    };
    if expect.is_some_and(|known| known != identity(&stat)) {
        return Ok(Fate::Gone);
    }
    let flags = if is_folder(&stat) {
        let folder = match open_in(dir.as_raw_fd(), name) {
            Err(error) if gone(&error) => return Ok(Fate::Gone),
            folder => folder?,
        };
        let meta = folder.metadata()?;
        if (meta.dev(), meta.ino()) != identity(&stat) {
            return Err(io::Error::other("папка сменилась во время удаления"));
        }
        if meta.dev() != device {
            return Err(io::Error::other("папка на другом томе"));
        }
        let before = tally.stayed;
        clear(&folder, path, device, tally);
        if tally.stayed > before {
            return Ok(Fate::Stayed);
        }
        libc::AT_REMOVEDIR
    } else {
        0
    };
    match unlink_in(dir, name, flags) {
        Err(error) if gone(&error) => Ok(Fate::Gone),
        Err(error) => Err(error),
        Ok(()) => {
            tally.removed += 1;
            Ok(Fate::Removed)
        }
    }
}

/// Deletes an object for good: the contents of a folder, which itself stays, or a file. An
/// object that is gone already is no failure.
pub(super) fn delete(path: &Path) -> io::Result<Tally> {
    let (Some(parent), Some(last)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::other("Нужен путь к файлу или папке."));
    };
    let parent = open_path(parent)?;
    let last = name(last)?;
    let mut tally = Tally::default();
    let stat = match stat_in(&parent, &last) {
        Err(error) if gone(&error) => return Ok(tally),
        stat => stat?,
    };
    if !is_folder(&stat) {
        match unlink_in(&parent, &last, 0) {
            Err(error) if gone(&error) => {}
            Err(error) => return Err(error),
            Ok(()) => tally.removed = 1,
        }
        return Ok(tally);
    }
    let folder = match open_in(parent.as_raw_fd(), &last) {
        Err(error) if gone(&error) => return Ok(tally),
        folder => folder?,
    };
    let meta = folder.metadata()?;
    if (meta.dev(), meta.ino()) != identity(&stat) {
        return Err(io::Error::other("папка сменилась во время удаления"));
    }
    clear(&folder, path, meta.dev(), &mut tally);
    Ok(tally)
}

/// Removes from a folder only the entries a look saw in it, each while it is still the same
/// file. An entry that came later, or took the place of one that was seen, stays.
pub(super) fn empty(path: &Path, seen: &[Seen]) -> io::Result<(Vec<Fate>, Tally)> {
    let dir = open_path(path)?;
    let device = dir.metadata()?.dev();
    let mut tally = Tally::default();
    let mut fates = Vec::with_capacity(seen.len());
    for entry in seen {
        let at = path.join(&entry.name);
        let known = Some((entry.device, entry.node));
        let fate = name(&entry.name)
            .and_then(|name| remove_in(&dir, &name, &at, device, known, &mut tally));
        fates.push(fate.unwrap_or_else(|error| {
            tally.stay(&at, error);
            Fate::Stayed
        }));
    }
    Ok((fates, tally))
}

/// Every folder from the home down to the object, and the object, lies on the home's volume.
pub(super) fn same_volume(home: &Path, path: &Path) -> bool {
    let device = |at: &Path| fs::symlink_metadata(at).ok().map(|meta| meta.dev());
    let Some(own) = device(home) else {
        return false;
    };
    path.ancestors()
        .take_while(|above| above.starts_with(home))
        .all(|above| device(above) == Some(own))
}
