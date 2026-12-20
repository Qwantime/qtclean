use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Instant,
};

#[cfg(target_os = "macos")]
mod bulk;
mod portable;
#[cfg(target_os = "macos")]
mod search;

pub fn physical(path: &Path) -> bool {
    path.is_absolute() && path.canonicalize().is_ok_and(|p| p == path)
}
pub fn preserved(path: &Path) -> bool {
    path.iter().any(|segment| {
        segment.to_str().is_some_and(|s| {
            [
                "backups",
                "backup",
                "recovery",
                "disaster-recovery",
                "local-backups",
                ".migration-private",
                ".trash",
                ".trashes",
                ".git",
            ]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
        })
    })
}
pub fn real_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// A walk stops after this many entries and reports what it has seen as partial.
const CAP: usize = 2_000_000;

/// Traverse overlapping findings once. Each row counts a hard link once within its own boundary.
pub fn measure_group<'a>(outer: &Path, members: &[&'a Path]) -> Vec<(&'a Path, (u64, bool))> {
    measure(&[(outer, members)])
}
/// Each member of a group with its size on disk and whether the walk did not see all of it.
pub type Measured<'a> = Vec<(&'a Path, (u64, bool))>;
/// Where a walk stops short: the folders it does not enter at all, such as the roots of other
/// projects, which count for nothing, a moment after which it reads nothing more, and the
/// groups, by their outermost folder, that the caller no longer needs once this says so.
#[derive(Default)]
pub struct Bounds<'a> {
    pub skipped: &'a [PathBuf],
    pub until: Option<Instant>,
    pub spared: Option<&'a (dyn Fn(&Path) -> bool + Sync)>,
}
/// `measure` within `bounds`: each group's sizes, or `None` for a group whose walk stopped
/// short, at the moment the bounds set or once they spared it.
pub fn measure_within<'a>(
    groups: &[(&Path, &[&'a Path])],
    bounds: &Bounds,
) -> Vec<Option<Measured<'a>>> {
    #[cfg(target_os = "macos")]
    return bulk::measure_within(groups, CAP, bounds);
    #[cfg(not(target_os = "macos"))]
    crate::host::each(groups, |(outer, members)| {
        portable::measure_within(outer, members, CAP, bounds)
    })
}
/// `measure` by `until`: each group's sizes, and for a group whose walk had not ended by then,
/// what it counted, every member partial: a size at least that large.
pub fn measure_by<'a>(groups: &[(&Path, &[&'a Path])], until: Instant) -> Vec<Measured<'a>> {
    let bounds = Bounds {
        until: Some(until),
        ..Bounds::default()
    };
    let at_least = |(sizes, late): (Measured<'a>, bool)| -> Measured<'a> {
        let sizes = sizes.into_iter();
        sizes
            .map(|(path, (bytes, partial))| (path, (bytes, partial || late)))
            .collect()
    };
    #[cfg(target_os = "macos")]
    return bulk::measure_cut(groups, CAP, &bounds)
        .into_iter()
        .map(at_least)
        .collect();
    #[cfg(not(target_os = "macos"))]
    crate::host::each(groups, |(outer, members)| {
        at_least(portable::walk(outer, members, CAP, &bounds))
    })
}
/// Measure several such groups together, so that all of their folders share the cores.
pub fn measure<'a>(groups: &[(&Path, &[&'a Path])]) -> Vec<(&'a Path, (u64, bool))> {
    #[cfg(target_os = "macos")]
    return bulk::measure(groups, CAP);
    #[cfg(not(target_os = "macos"))]
    crate::host::each(groups, |(outer, members)| {
        portable::measure_group(outer, members, CAP)
    })
    .into_iter()
    .flatten()
    .collect()
}

/// A regular file as a walk met it, without opening it.
#[cfg(unix)]
pub struct Listed {
    pub path: PathBuf,
    /// On disk, in the whole 512-byte blocks that stat reports.
    pub bytes: u64,
    /// The length of the content.
    pub length: u64,
    pub device: u64,
    pub node: u64,
    /// Where a walk that reads one folder after another meets the file: the smaller comes
    /// first. Of several names of one file, the one with the smallest is the one such a
    /// walk sees first.
    pub order: Vec<usize>,
}
#[cfg(unix)]
impl Listed {
    /// What lstat says, for a regular file of at least `least` bytes on disk.
    fn of(path: PathBuf, meta: &fs::Metadata, order: Vec<usize>, least: u64) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let bytes = meta.blocks() * 512;
        (meta.is_file() && bytes >= least).then(|| Self {
            path,
            bytes,
            length: meta.len(),
            device: meta.dev(),
            node: meta.ino(),
            order,
        })
    }
}

/// Calls `found` for every regular file of at least `least` bytes on disk under the roots, on
/// all cores: both callbacks run on worker threads and in no particular order.
///
/// A root may be a file, and a root that is a link to a folder is walked. Below a root no link
/// is followed, the walk stays on the root's file system, and a folder is entered only when
/// `descend` allows it. A file with several names is found under each of them, and under each
/// root that leads to it: `Listed::order` tells which came first. What cannot be read is
/// passed over. Returns whether the walk was cut: it stops at the first folder it would open
/// after `cap` entries, the roots included.
#[cfg(unix)]
pub fn files(
    roots: &[PathBuf],
    cap: usize,
    least: u64,
    descend: impl Fn(&Path) -> bool + Sync,
    found: impl Fn(Listed) + Sync,
) -> bool {
    #[cfg(target_os = "macos")]
    return search::files(roots, cap, least, descend, found);
    #[cfg(not(target_os = "macos"))]
    portable::files(roots, cap, least, descend, found)
}

/// Total and available bytes of the volume that holds `path`.
pub fn volume(path: &Path) -> Option<(u64, u64)> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
        if unsafe { libc::statfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
            return None;
        }
        let stat = unsafe { stat.assume_init() };
        let block = u64::from(stat.f_bsize);
        Some((stat.f_blocks * block, stat.f_bavail * block))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

pub fn small_file(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    if !real_file(path) {
        return Err(io::Error::other("ожидался обычный файл"));
    }
    let mut data = Vec::new();
    fs::File::open(path)?.take(cap + 1).read_to_end(&mut data)?;
    if data.len() as u64 > cap {
        return Err(io::Error::other("слишком большой файл"));
    }
    Ok(data)
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn nested_findings_count_hard_links_once_per_boundary() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        let file = root.join("a");
        fs::write(&file, vec![1u8; 65536]).unwrap();
        fs::hard_link(&file, sub.join("b")).unwrap();
        let usage = measure_group(root, &[root, &sub]);
        let size = fs::metadata(&file).unwrap().blocks() * 512;
        let folder = fs::metadata(&sub).unwrap().blocks() * 512;
        assert_eq!(
            usage[0].1,
            (
                fs::metadata(root).unwrap().blocks() * 512 + folder + size,
                false
            )
        );
        assert_eq!(usage[1].1, (folder + size, false));
    }

    #[cfg(target_os = "macos")]
    fn folder(root: &Path, name: &str) -> std::path::PathBuf {
        let path = root.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
    #[cfg(target_os = "macos")]
    fn mode(path: &Path, bits: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
    }

    /// Three folders of the fixture are unreadable until this opens them for the cleanup.
    #[cfg(target_os = "macos")]
    fn unlock(root: &Path) {
        for dir in ["closed", "listed", "bare"] {
            mode(&root.join(dir), 0o755);
        }
    }

    /// Everything the two walks may read differently, in one tree.
    #[cfg(target_os = "macos")]
    fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
        use std::io::Write;
        use std::os::unix::{
            ffi::OsStrExt,
            fs::{FileExt, symlink},
            io::{AsRawFd, FromRawFd},
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (a, b) = (folder(&root, "a"), folder(&root, "b"));
        let deep = folder(&root, "a/deep/deeper/deepest");
        fs::write(a.join("data"), vec![7u8; 300_000]).unwrap();
        fs::write(deep.join("leaf"), b"leaf").unwrap();
        // Hard links inside one finding, in a nested one and in a neighbour.
        for twin in [a.join("twin"), deep.join("nested-twin"), b.join("far-twin")] {
            fs::hard_link(a.join("data"), twin).unwrap();
        }
        // Links to a folder, to a file and to nothing are measured as links.
        symlink(&a, root.join("to-folder")).unwrap();
        symlink(a.join("data"), b.join("to-file")).unwrap();
        symlink("nowhere", b.join("dangling")).unwrap();
        let sparse = fs::File::create(b.join("sparse")).unwrap();
        sparse.set_len(64 << 20).unwrap();
        sparse.write_all_at(b"tail", 32 << 20).unwrap();
        // APFS reports a sparse file's final allocation only once it reaches the disk, about
        // ten seconds later; the two walks compared below must both see that final size.
        sparse.sync_all().unwrap();
        // A clone shares its blocks; a resource fork and a large attribute add their own.
        fs::copy(a.join("data"), b.join("clone")).unwrap();
        fs::write(b.join("clone/..namedfork/rsrc"), vec![1u8; 100_000]).unwrap();
        let tagged = b.join("tagged");
        fs::write(&tagged, b"x").unwrap();
        let (file, name) = (
            std::ffi::CString::new(tagged.as_os_str().as_bytes()).unwrap(),
            c"dev.qtclean.test",
        );
        let value = [9u8; 50_000];
        let set = unsafe {
            libc::setxattr(
                file.as_ptr(),
                name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                0,
            )
        };
        assert_eq!(set, 0);
        let pipe = std::ffi::CString::new(root.join("pipe").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        // More entries than one reply of the system holds.
        let wide = folder(&root, "wide");
        for i in 0..3000 {
            fs::write(wide.join(format!("an-entry-with-a-long-name-{i:05}")), b"x").unwrap();
        }
        // Closed, listable without access to the entries, and the same but empty.
        let (closed, listed, bare) = (
            folder(&root, "closed"),
            folder(&root, "listed"),
            folder(&root, "bare"),
        );
        for dir in [&closed, &listed] {
            fs::write(dir.join("inside"), vec![1u8; 5000]).unwrap();
            fs::create_dir(dir.join("sub")).unwrap();
        }
        mode(&closed, 0o000);
        mode(&listed, 0o444);
        mode(&bare, 0o444);
        // The folder can still be named in a system call; the file inside it cannot.
        let long = folder(&root, &vec!["n".repeat(200); 4].join("/"));
        let (handle, name) = (
            fs::File::open(&long).unwrap(),
            std::ffi::CString::new("f".repeat(200)).unwrap(),
        );
        let flags = libc::O_CREAT | libc::O_WRONLY;
        let made = unsafe { libc::openat(handle.as_raw_fd(), name.as_ptr(), flags, 0o600) };
        assert!(made >= 0);
        unsafe { fs::File::from_raw_fd(made) }
            .write_all(&[1u8; 5000])
            .unwrap();
        (tmp, root)
    }

    /// The bulk walk has to report what the walkdir walk reports, byte for byte.
    #[cfg(target_os = "macos")]
    #[test]
    fn bulk_walk_reports_exactly_what_walkdir_reports() {
        let (tmp, root) = fixture();
        let paths = [
            "",
            "a",
            "a/deep",
            "a/deep/deeper/deepest",
            "a/twin",
            "b",
            "b/sparse",
            "to-folder",
            "wide",
            "closed",
            "closed/inside",
            "listed",
            "listed/sub",
            "bare",
            "missing",
            // A repeated path and one outside the walk keep their old answers too.
            "a",
            "..",
            &vec!["n".repeat(200); 4].join("/"),
        ]
        .map(|inside| match inside {
            "" => root.clone(),
            ".." => tmp.path().to_path_buf(),
            _ => root.join(inside),
        });
        let members: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
        let starts = [0, 1, 4, 5, 7, 9, 11, 13, 14];
        let both: Vec<_> = starts
            .iter()
            .map(|&i| {
                (
                    measure_group(members[i], &members),
                    portable::measure_group(members[i], &members, CAP),
                )
            })
            .collect();
        let groups = [
            (members[1], &members[1..5]),
            (members[5], &members[5..7]),
            (members[8], &members[8..9]),
        ];
        let together = measure(&groups);
        let apart: Vec<_> = groups
            .iter()
            .flat_map(|(outer, inside)| portable::measure_group(outer, inside, CAP))
            .collect();
        unlock(&root);
        for (new, old) in &both {
            assert_eq!(new, old);
        }
        assert_eq!(together, apart);
        // The fixture did produce the cases it is meant to cover.
        let whole = &both[0].0;
        let partial = |i: usize| whole[i].1.1;
        assert!(whole[0].1.0 > 300_000 && partial(0));
        assert!(!partial(15) && !partial(5) && !partial(8) && !partial(13));
        assert!(partial(9) && partial(11) && partial(14) && partial(17));
        assert_eq!(whole[1].1, (0, true));
        assert!(whole[6].1.0 < 1 << 20);
    }

    /// Past the cap the answer depends on the order of the entries, so it comes from walkdir.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_walk_past_the_cap_reports_what_walkdir_reports() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let sub = folder(root, "sub");
        for i in 0..20 {
            fs::write(sub.join(format!("file-{i}")), vec![1u8; 5000]).unwrap();
        }
        let missing = root.join("missing");
        let members = [root, sub.as_path(), missing.as_path()];
        // The root, the folder and its twenty files: nothing is cut at 22.
        let whole = bulk::measure(&[(root, &members)], 22);
        assert_eq!(whole, portable::measure_group(root, &members, 22));
        assert!(!whole[0].1.1 && !whole[1].1.1);
        let cut = bulk::measure(&[(root, &members)], 21);
        assert_eq!(cut, portable::measure_group(root, &members, 21));
        assert!(cut.iter().all(|(_, (_, partial))| *partial));
        let one = fs::metadata(sub.join("file-0")).unwrap().blocks() * 512;
        assert_eq!(cut[0].1.0 + one, whole[0].1.0);
        assert_eq!(cut[2].1, (0, true));
    }

    /// The bulk search has to find the files of the walkdir search, with the same facts and
    /// in the same order once they are sorted by it.
    #[cfg(target_os = "macos")]
    #[test]
    fn bulk_search_finds_what_the_walkdir_search_finds_in_its_order() {
        use std::sync::Mutex;
        let (_tmp, root) = fixture();
        // A folder, a file, a link to a folder, a link to a file, nothing, the folder again.
        let roots = ["", "a/twin", "to-folder", "b/to-file", "missing", "wide"]
            .map(|inside| root.join(inside));
        let open = |dir: &Path| !dir.ends_with("deeper");
        let search = |bulk: bool, least: u64, cap: usize| {
            let found = Mutex::new(Vec::new());
            let keep = |file: Listed| found.lock().unwrap().push(file);
            let limited = if bulk {
                search::files(&roots, cap, least, open, keep)
            } else {
                portable::files(&roots, cap, least, open, keep)
            };
            let mut found = found.into_inner().unwrap();
            found.sort_by(|a, b| a.order.cmp(&b.order));
            let facts = |f: Listed| (f.path, f.bytes, f.length, f.device, f.node);
            (found.into_iter().map(facts).collect::<Vec<_>>(), limited)
        };
        let both = [0, 4096, 200_000].map(|least| {
            (
                search(true, least, usize::MAX),
                search(false, least, usize::MAX),
            )
        });
        let cut = (search(true, 0, 500).1, search(false, 0, 500).1);
        unlock(&root);
        for (bulk, walkdir) in &both {
            assert_eq!(bulk, walkdir);
        }
        assert_eq!(cut, (true, true));
        // Every case of the fixture is there: the wide folder twice, the file given as a root,
        // both names of a hard link, and nothing from the folder that was not to be entered.
        let (all, limited) = &both[0].0;
        let named = |name: &str| all.iter().filter(|f| f.0.ends_with(name)).count();
        assert!(!limited && all.len() > 6000, "{}", all.len());
        assert_eq!((named("twin"), named("data"), named("leaf")), (3, 2, 0));
        assert_eq!(both[2].0.0.len(), 7);
    }

    /// A listing asks whether to go on after every so many entries and ends when it is told to:
    /// a folder of more entries than the deadline leaves time to list is given up in the middle.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_listing_ends_in_the_middle_of_a_folder_when_it_is_told_to() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for n in 0..3_000 {
            fs::write(root.join(format!("f{n}")), b"").unwrap();
        }
        let mut buffer = vec![0u8; 64 * 1024];
        let asked = std::cell::Cell::new(0);
        let stop = || {
            asked.set(asked.get() + 1);
            true
        };
        let mut handed = 0;
        let end = bulk::list(&root, false, &mut buffer, stop, |_, _| handed += 1);
        assert!(matches!(end, bulk::End::Stopped));
        assert_eq!((asked.get(), handed), (1, 1024));
    }

    /// The walkdir walk asks whether a group is still needed once a folder, not once an entry.
    #[test]
    fn the_walkdir_walk_asks_whether_it_is_still_needed_once_a_folder() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        for n in 0..50 {
            fs::write(sub.join(format!("f{n}")), b"x").unwrap();
        }
        let asked = AtomicUsize::new(0);
        let spared = |_: &Path| {
            asked.fetch_add(1, Relaxed);
            false
        };
        let bounds = Bounds {
            spared: Some(&spared),
            ..Bounds::default()
        };
        let members = [root.as_path()];
        assert!(portable::measure_within(&root, &members, CAP, &bounds).is_some());
        assert_eq!(asked.load(Relaxed), 2);
    }

    /// A walk given up at its deadline says so; one with time enough measures as ever.
    #[test]
    fn a_walk_past_its_deadline_says_so_and_one_in_time_measures_as_ever() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let deep = root.join("a/b");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("data"), vec![1; 10_000]).unwrap();
        let members = [root.as_path(), deep.as_path()];
        let now = Bounds {
            until: Some(std::time::Instant::now()),
            ..Bounds::default()
        };
        assert_eq!(measure_within(&[(&root, &members)], &now), [None]);
        let far = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let far = Bounds {
            until: Some(far),
            ..Bounds::default()
        };
        let measured = measure_within(&[(&root, &members)], &far);
        assert_eq!(measured, [Some(measure_group(&root, &members))]);
    }
}
