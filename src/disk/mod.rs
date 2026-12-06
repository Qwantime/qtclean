use std::{fs, io, path::Path};

#[cfg(target_os = "macos")]
mod bulk;
mod portable;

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

    /// The bulk walk has to report what the walkdir walk reports, byte for byte.
    #[cfg(target_os = "macos")]
    #[test]
    fn bulk_walk_reports_exactly_what_walkdir_reports() {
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

        let deeper = a.join("deep");
        let paths = [
            root.clone(),
            a.clone(),
            deeper,
            deep,
            a.join("twin"),
            b.clone(),
            b.join("sparse"),
            root.join("to-folder"),
            wide.clone(),
            closed.clone(),
            closed.join("inside"),
            listed.clone(),
            listed.join("sub"),
            bare.clone(),
            root.join("missing"),
            // A repeated path and one outside the walk keep their old answers too.
            a.clone(),
            tmp.path().to_path_buf(),
            long,
        ];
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
        for dir in [&closed, &listed, &bare] {
            mode(dir, 0o755);
        }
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
}
