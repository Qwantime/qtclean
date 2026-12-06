//! The owner's own large files and exact copies, wherever they lie in the home folder. These
//! are not leftovers of a project and nothing proves them unneeded: the engine only finds
//! and measures them, and moves one to the Trash on the owner's decision for that file.
use super::owner;
use crate::{
    cleanup::{Outcome, metadata_stamp},
    disk::{self, Listed},
    host::{Activity, each},
    model::digest,
    timeline,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, hash_map::Entry},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};

/// A search stops after this many entries and says so.
const WALKED: usize = 5_000_000;
/// Reading every candidate to the end is bounded: beyond this the answer is marked limited.
const HASHED: u64 = 64 * 1024 * 1024 * 1024;
const EDGE: u64 = 64 * 1024;
/// Folders that are one object to their owner. Their insides are not offered file by file.
const BUNDLES: &[&str] = &[
    "app",
    "framework",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "imovielibrary",
    "fcpbundle",
    "logicx",
    "band",
    "xcarchive",
    "sparsebundle",
];

fn kind(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "m4v" | "webm" | "wmv" | "flv" | "ts" => "video",
        "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "aiff" => "audio",
        "jpg" | "jpeg" | "png" | "heic" | "tiff" | "psd" | "gif" | "webp" | "bmp" | "cr2"
        | "nef" | "dng" => "image",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => "archive",
        "dmg" | "iso" | "img" | "vmdk" | "qcow2" | "vdi" | "vhd" | "sparseimage" | "raw" => "disk",
        "pkg" | "ipa" | "apk" | "deb" | "rpm" | "msi" | "exe" | "appimage" => "package",
        "pdf" | "doc" | "docx" | "ppt" | "pptx" | "xls" | "xlsx" | "key" | "pages" | "numbers"
        | "epub" => "document",
        "sqlite" | "sqlite3" | "db" | "sql" | "dump" | "bak" => "database",
        "gguf" | "safetensors" | "onnx" | "pt" | "pth" | "ckpt" => "model",
        _ => "other",
    }
}

/// What a walk through the owner's folders stays out of.
fn closed(dir: &Path, home: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default();
    name == ".git"
        || name == ".Trash"
        || dir.parent() == Some(home) && name == "Library"
        || dir
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| BUNDLES.contains(&e.to_ascii_lowercase().as_str()))
}

/// Regular files of at least `least` bytes on disk under the roots, and whether the walk was
/// cut short. A file that several names or several roots lead to comes once, under the name
/// that a walk through one folder after another meets first.
fn each_file(home: &Path, roots: &[PathBuf], least: u64) -> (Vec<Listed>, bool) {
    let files: Mutex<HashMap<(u64, u64), Listed>> = Mutex::default();
    let open = |dir: &Path| !closed(dir, home);
    let limited = disk::files(roots, WALKED, least, open, |file| {
        match files.lock().unwrap().entry((file.device, file.node)) {
            Entry::Occupied(first) if first.get().order <= file.order => {}
            Entry::Occupied(mut later) => {
                later.insert(file);
            }
            Entry::Vacant(free) => {
                free.insert(file);
            }
        }
    });
    (files.into_inner().unwrap().into_values().collect(), limited)
}

#[derive(Serialize)]
pub struct Large {
    files: Vec<Big>,
    /// Bytes on disk of every file at or above the threshold, shown or not.
    total: u64,
    count: usize,
    limited: bool,
}
#[derive(Serialize)]
struct Big {
    path: PathBuf,
    bytes: u64,
    modified: Option<u64>,
    kind: &'static str,
}

/// The largest files under the roots, largest first. A file with several hard links counts
/// once.
pub fn large(home: &Path, roots: &[PathBuf], least: u64, shown: usize) -> Large {
    let (found, limited) = each_file(home, roots, least);
    let mut files: Vec<_> = found.into_iter().map(|f| (f.bytes, f.path)).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Large {
        total: files.iter().map(|f| f.0).sum(),
        count: files.len(),
        limited,
        files: files
            .into_iter()
            .take(shown)
            .map(|(bytes, path)| Big {
                modified: timeline::changed(&path),
                kind: kind(&path),
                bytes,
                path,
            })
            .collect(),
    }
}

/// The hash of the first and the last 64 KiB: cheap, and files that differ anywhere there
/// are told apart without being read through.
fn edges(path: &Path, len: u64) -> io::Result<[u8; 32]> {
    use std::io::{Seek, SeekFrom};
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut part = vec![0; EDGE.min(len) as usize];
    file.read_exact(&mut part)?;
    hash.update(&part);
    if len > 2 * EDGE {
        file.seek(SeekFrom::End(-(EDGE as i64)))?;
        file.read_exact(&mut part)?;
        hash.update(&part);
    }
    Ok(hash.finalize().into())
}

fn whole(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut part = vec![0; 1024 * 1024];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(hash.finalize().into()),
            n => hash.update(&part[..n]),
        }
    }
}

/// Where the file's first block lies on the device. Copies made by APFS cloning share their
/// blocks: they have the same content and the same place, and removing one frees nothing.
#[cfg(target_os = "macos")]
fn first_block(path: &Path) -> Option<i64> {
    use std::os::fd::AsRawFd;
    // <sys/fcntl.h> declares this structure under `#pragma pack(4)`.
    #[repr(C, packed(4))]
    struct Extent {
        flags: u32,
        contiguous: i64,
        offset: i64,
    }
    const F_LOG2PHYS_EXT: libc::c_int = 65;
    let file = fs::File::open(path).ok()?;
    let mut extent = Extent {
        flags: 0,
        contiguous: 4096,
        offset: 0,
    };
    let answered = unsafe { libc::fcntl(file.as_raw_fd(), F_LOG2PHYS_EXT, &mut extent) };
    (answered == 0).then_some(extent.offset)
}
#[cfg(not(target_os = "macos"))]
fn first_block(_: &Path) -> Option<i64> {
    None
}

#[derive(Serialize)]
pub struct Duplicates {
    groups: Vec<Copies>,
    /// Bytes that would come back if one file of every group stayed.
    wasted: u64,
    limited: bool,
}
#[derive(Serialize)]
struct Copies {
    bytes: u64,
    wasted: u64,
    files: Vec<Copy>,
}
#[derive(Serialize)]
struct Copy {
    path: PathBuf,
    modified: Option<u64>,
    /// Shares its blocks with another file of the group (an APFS clone): removing one of
    /// them frees nothing while the other stays.
    shared: bool,
}

/// A candidate: where it is, its device and its bytes on disk.
type Candidate = (PathBuf, u64, u64);

/// Divides every group of two or more files by what `mark` reads from each file, on all
/// cores. A file that gives no mark leaves its group.
fn split<K: Ord + Clone + Send + Sync, M: Ord + Send>(
    groups: impl IntoIterator<Item = (K, Vec<Candidate>)>,
    mark: impl Fn(&K, &Candidate) -> Option<M> + Sync,
) -> BTreeMap<(K, M), Vec<Candidate>> {
    let files: Vec<(K, Candidate)> = groups
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .flat_map(|(group, files)| files.into_iter().map(move |file| (group.clone(), file)))
        .collect();
    let marks = each(&files, |(group, file)| mark(group, file));
    let mut parts: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for ((group, file), mark) in files.into_iter().zip(marks) {
        if let Some(mark) = mark {
            parts.entry((group, mark)).or_default().push(file);
        }
    }
    parts
}

/// Files with the same content under the roots. Hard links to one file are one file. The
/// content is compared by size, then by the edges, then by SHA-256 of the whole file.
pub fn duplicates(home: &Path, roots: &[PathBuf], least: u64, shown: usize) -> Duplicates {
    // By logical size, one entry for every file however many hard links name it.
    let (found, limited) = each_file(home, roots, least);
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for file in found {
        let sized = by_size.entry(file.length).or_default();
        sized.push((file.path, file.device, file.bytes));
    }
    // Every step narrows the files that are still alike, and reads them on all cores.
    let alike = split(
        by_size.into_iter().filter(|(len, _)| *len > 0),
        |len, file| edges(&file.0, *len).ok(),
    );
    let budget = AtomicU64::new(HASHED);
    let spent = AtomicBool::new(false);
    let same = split(alike, |(len, _), file| {
        let taken = budget.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(*len));
        if taken.is_err() {
            spent.store(true, Relaxed);
        }
        taken.ok().and_then(|_| whole(&file.0).ok())
    });
    let limited = limited || spent.load(Relaxed);
    let mut groups: Vec<_> = same
        .into_values()
        .filter(|files| files.len() > 1)
        .map(copies)
        .collect();
    groups.sort_by(|a, b| {
        b.wasted
            .cmp(&a.wasted)
            .then_with(|| a.files[0].path.cmp(&b.files[0].path))
    });
    Duplicates {
        wasted: groups.iter().map(|g| g.wasted).sum(),
        limited,
        groups: groups.into_iter().take(shown).collect(),
    }
}

fn copies(mut files: Vec<Candidate>) -> Copies {
    files.sort();
    let bytes = files[0].2;
    // Files that begin at the same place of the same device are stored once.
    let places: Vec<_> = files
        .iter()
        .map(|(path, device, _)| first_block(path).map(|block| (*device, block)))
        .collect();
    let times = |place: &Option<(u64, i64)>| places.iter().filter(|other| *other == place).count();
    let mut stored: Vec<_> = places.iter().flatten().collect();
    stored.sort();
    stored.dedup();
    let unplaced = places.iter().filter(|place| place.is_none()).count();
    Copies {
        bytes,
        wasted: bytes * ((stored.len() + unplaced) as u64).saturating_sub(1),
        files: files
            .into_iter()
            .zip(&places)
            .map(|((path, ..), place)| Copy {
                modified: timeline::changed(&path),
                shared: place.is_some() && times(place) > 1,
                path,
            })
            .collect(),
    }
}

#[derive(Serialize)]
pub struct Preview {
    path: PathBuf,
    /// Present when the file may go as it stands now.
    token: Option<String>,
    reason: Option<String>,
}

/// Why this file stays, or the token that confirms moving exactly this file.
fn decide(home: &Path, path: &Path, activity: &Activity) -> Result<String, String> {
    let refuse = |text: &str| Err(text.to_owned());
    if !disk::physical(path) || !disk::real_file(path) {
        return refuse("Нужен обычный файл по своему настоящему пути.");
    }
    let Ok(relative) = path.strip_prefix(home) else {
        return refuse("Файл вне домашней папки.");
    };
    if relative.starts_with("Library") || relative.starts_with(".Trash") {
        return refuse("Данные приложений macOS очищаются в самих приложениях.");
    }
    let sealed = relative
        .parent()
        .into_iter()
        .flat_map(Path::iter)
        .any(|part| {
            part == ".git"
                || Path::new(part)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| BUNDLES.contains(&e.to_ascii_lowercase().as_str()))
        });
    if sealed {
        return refuse("Файл лежит внутри пакета приложения или служебной папки Git.");
    }
    match owner::tracked(path) {
        Ok(false) => {}
        Ok(true) => return refuse("Файл под Git. Удалите его через Git."),
        Err(error) => return Err(error.to_string()),
    }
    if let Some(name) = activity.user(path) {
        return Err(format!("Файл открыт программой «{name}»."));
    }
    let stamp = metadata_stamp(path).map_err(|e| e.to_string())?;
    serde_json::to_vec(&("file-v1", path, stamp))
        .map(|seed| digest(&seed))
        .map_err(|e| e.to_string())
}

pub fn preview(home: &Path, paths: &[PathBuf]) -> io::Result<Vec<Preview>> {
    let activity = Activity::observe()?;
    Ok(paths
        .iter()
        .map(|path| {
            let (token, reason) = match decide(home, path, &activity) {
                Ok(token) => (Some(token), None),
                Err(reason) => (None, Some(reason)),
            };
            Preview {
                path: path.clone(),
                token,
                reason,
            }
        })
        .collect())
}

/// A list of copies may be hours old. The file that stays must still be there, be another
/// file, and hold the same content now.
#[cfg(any(target_os = "macos", test))]
fn still_a_copy(path: &Path, kept: &Path) -> io::Result<()> {
    let gone = || io::Error::other("Остающаяся копия изменилась или исчезла. Обновите список.");
    if !disk::physical(kept) || !disk::real_file(kept) || kept == path {
        return Err(gone());
    }
    let (a, b) = (fs::metadata(path)?, fs::metadata(kept)?);
    if a.len() != b.len() || whole(path)? != whole(kept)? {
        return Err(gone());
    }
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
fn recycle_with(
    home: &Path,
    path: &Path,
    proof: (&str, Option<&Path>),
    activity: &Activity,
    recycler: impl FnOnce(&Path) -> io::Result<Option<PathBuf>>,
) -> io::Result<Outcome> {
    let (token, kept) = proof;
    match decide(home, path, activity) {
        Ok(current) if current == token => {
            if let Some(kept) = kept {
                still_a_copy(path, kept)?;
            }
            Ok(Outcome::single(path.to_path_buf(), recycler(path)?))
        }
        Ok(_) => Err(io::Error::other(
            "Файл изменился после выбора. Обновите список.",
        )),
        Err(reason) => Err(io::Error::other(reason)),
    }
}

/// Moves one file to the Finder Trash when it is still the file the owner confirmed. A file
/// removed as a duplicate names the copy that stays, and goes only while that copy holds
/// the same content.
pub fn recycle(home: &Path, path: &Path, token: &str, kept: Option<&Path>) -> io::Result<Outcome> {
    #[cfg(target_os = "macos")]
    return recycle_with(home, path, (token, kept), &Activity::observe()?, |object| {
        // Open files are read once more at the last moment before the move.
        if let Some(name) = Activity::observe()?.user(object) {
            return Err(io::Error::other(format!(
                "Файл открыт программой «{name}»."
            )));
        }
        crate::cleanup::mac_trash(object)
    });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (home, path, token, kept);
        Err(io::Error::other("Перенос в Корзину доступен в macOS."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for dir in [
            "Movies",
            "Downloads/Old.app/Contents",
            "Library/Caches",
            "Work/repo/.git/objects",
        ] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        (temp, home)
    }

    fn fill(path: &Path, len: usize, seed: u8) {
        let bytes: Vec<u8> = (0..len).map(|i| (i % 251) as u8 ^ seed).collect();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn large_files_are_ranked_once_and_closed_folders_are_left_alone() {
        let (_temp, home) = tree();
        fill(&home.join("Movies/film.mkv"), 900_000, 1);
        fill(&home.join("Downloads/course.zip"), 400_000, 2);
        fill(&home.join("Downloads/note.txt"), 100, 3);
        fs::hard_link(
            home.join("Movies/film.mkv"),
            home.join("Movies/film-link.mkv"),
        )
        .unwrap();
        for hidden in [
            "Downloads/Old.app/Contents/binary",
            "Library/Caches/blob",
            "Work/repo/.git/objects/pack",
        ] {
            fill(&home.join(hidden), 800_000, 4);
        }
        let found =
            serde_json::to_value(large(&home, std::slice::from_ref(&home), 200_000, 10)).unwrap();
        let rows: Vec<_> = found["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["kind"].as_str().unwrap(),
                    f["bytes"].as_u64().unwrap() >= 400_000,
                )
            })
            .collect();
        assert_eq!(rows, [("video", true), ("archive", true)], "{found}");
        assert_eq!(
            (&found["count"], &found["limited"]),
            (&2.into(), &false.into())
        );
        let first = found["files"][0]["path"].as_str().unwrap();
        assert!(first.starts_with(home.join("Movies/film").to_str().unwrap()));
    }

    #[test]
    fn exact_copies_are_grouped_and_near_copies_are_not() {
        let (_temp, home) = tree();
        let at = |name: &str| home.join("Downloads").join(name);
        fill(&at("a.bin"), 300_000, 1);
        // Written anew: `fs::copy` clones on APFS, and a clone shares its blocks.
        fill(&at("b.bin"), 300_000, 1);
        fill(&home.join("Movies/c.bin"), 300_000, 1);
        fs::hard_link(at("a.bin"), at("a-link.bin")).unwrap();
        // The same size and the same edges, another middle.
        let mut near = fs::read(at("a.bin")).unwrap();
        near[150_000] ^= 0xff;
        fs::write(at("near.bin"), near).unwrap();
        fill(&at("other.bin"), 300_000, 9);
        fill(&at("small.bin"), 10, 1);
        fill(&at("small-copy.bin"), 10, 1);

        let found =
            serde_json::to_value(duplicates(&home, std::slice::from_ref(&home), 100_000, 10))
                .unwrap();
        let groups = found["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1, "{found}");
        let names: Vec<_> = groups[0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                Path::new(f["path"].as_str().unwrap())
                    .file_name()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(names.len(), 3, "a hard link is the same file: {found}");
        assert!(names.contains(&"b.bin".into()) && names.contains(&"c.bin".into()));
        let stored = groups[0]["bytes"].as_u64().unwrap();
        assert_eq!(found["wasted"], serde_json::json!(stored * 2));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_clone_is_a_copy_that_frees_nothing() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let (_temp, home) = tree();
        let (original, clone) = (home.join("Movies/a.bin"), home.join("Movies/a-clone.bin"));
        fill(&original, 300_000, 5);
        let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).unwrap();
        if unsafe { libc::clonefile(c(&original).as_ptr(), c(&clone).as_ptr(), 0) } != 0 {
            // The volume under the temporary folder does not clone files.
            return;
        }
        let found =
            serde_json::to_value(duplicates(&home, std::slice::from_ref(&home), 100_000, 10))
                .unwrap();
        let files = found["groups"][0]["files"].as_array().unwrap();
        assert_eq!(files.len(), 2, "{found}");
        // Neither frees anything while the other stays, so both carry the mark.
        assert_eq!(
            (&files[0]["shared"], &files[1]["shared"]),
            (&true.into(), &true.into())
        );
        assert_eq!(found["wasted"], 0);
        // A third file written anew is stored a second time.
        fill(&home.join("Movies/a-fresh.bin"), 300_000, 5);
        let found =
            serde_json::to_value(duplicates(&home, std::slice::from_ref(&home), 100_000, 10))
                .unwrap();
        let shared: Vec<_> = found["groups"][0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["shared"] == true)
            .collect();
        assert_eq!(shared.iter().filter(|s| **s).count(), 2, "{found}");
        assert_eq!(found["wasted"], found["groups"][0]["bytes"]);
    }

    #[test]
    fn one_file_goes_only_as_the_file_the_owner_confirmed() {
        let (_temp, home) = tree();
        let file = home.join("Downloads/course.zip");
        fill(&file, 5000, 1);
        fill(&home.join("Library/Caches/blob"), 5000, 1);
        fill(&home.join("Downloads/Old.app/Contents/binary"), 5000, 1);
        std::os::unix::fs::symlink(&file, home.join("Downloads/alias.zip")).unwrap();
        let idle = Activity::fixed(&[]);
        let token = decide(&home, &file, &idle).unwrap();
        for kept in [
            "Library/Caches/blob",
            "Downloads/Old.app/Contents/binary",
            "Downloads/alias.zip",
            "Downloads",
            "Downloads/absent.zip",
        ] {
            assert!(decide(&home, &home.join(kept), &idle).is_err(), "{kept}");
        }
        assert!(decide(Path::new("/elsewhere"), &file, &idle).is_err());
        assert!(decide(&home, &file, &Activity::fixed(&[&file])).is_err());

        let moved = std::cell::Cell::new(0);
        let recycler = |_: &Path| {
            moved.set(moved.get() + 1);
            Ok(Some(PathBuf::from("/trash/course.zip")))
        };
        assert!(recycle_with(&home, &file, ("stale", None), &idle, recycler).is_err());
        fill(&file, 5001, 1);
        assert!(recycle_with(&home, &file, (&token, None), &idle, recycler).is_err());
        let fresh = decide(&home, &file, &idle).unwrap();
        // Removed as a duplicate, the file goes only while the copy that stays is still
        // there, is another file and holds the same content.
        let kept = home.join("Movies/course-copy.zip");
        for wrong in [&kept, &file, &home.join("Downloads/alias.zip")] {
            assert!(recycle_with(&home, &file, (&fresh, Some(wrong)), &idle, recycler).is_err());
        }
        fill(&kept, 5001, 2);
        assert!(recycle_with(&home, &file, (&fresh, Some(&kept)), &idle, recycler).is_err());
        assert_eq!(moved.get(), 0);
        fill(&kept, 5001, 1);
        let outcome = recycle_with(&home, &file, (&fresh, Some(&kept)), &idle, recycler).unwrap();
        assert_eq!(moved.get(), 1);
        assert_eq!(
            serde_json::to_value(outcome).unwrap()["moved"][0]["trash"],
            "/trash/course.zip"
        );
    }
}
