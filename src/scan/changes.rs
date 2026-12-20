//! What changed on disk since an earlier inventory. macOS keeps a journal of changed
//! directories for every volume (FSEvents); asking it usually costs milliseconds, where
//! measuring the same folders again costs most of a minute. But after millions of files were
//! made and removed anywhere on the volume, the journal answers only once it has caught up
//! with them, minutes later. So it is asked from the start of a scan, on a thread of its own,
//! and nothing waits for it. Any doubt about the journal answers `None`, and the caller
//! measures everything.
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", test))]
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A point in the journal of the volume that holds the home folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    event: u64,
    /// The journal's identity. A journal that was reset counts from another history.
    volume: String,
}

/// Directories whose contents changed, sorted. `deep` ones changed somewhere below as well.
#[derive(Debug, Default)]
pub struct Changes {
    shallow: Vec<PathBuf>,
    deep: Vec<PathBuf>,
}

impl Changes {
    #[cfg(test)]
    fn settled(mut self) -> Self {
        for list in [&mut self.shallow, &mut self.deep] {
            list.sort();
            list.dedup();
        }
        self
    }

    /// Whether a measured folder may hold something else than it did at the mark: a change
    /// inside it, a change of its own entry in the parent, or an unread change above it.
    /// Paths sort by their parts, so everything inside a folder follows it in one run.
    pub fn touch(&self, folder: &Path) -> bool {
        let inside = |list: &[PathBuf]| {
            let from = list.partition_point(|changed| changed.as_path() < folder);
            list.get(from)
                .is_some_and(|changed| changed.starts_with(folder))
        };
        let listed = |list: &[PathBuf], path: &Path| {
            list.binary_search_by(|c| c.as_path().cmp(path)).is_ok()
        };
        inside(&self.shallow)
            || inside(&self.deep)
            || folder
                .parent()
                .is_some_and(|parent| listed(&self.shallow, parent))
            || folder.ancestors().any(|above| listed(&self.deep, above))
    }
}

/// What a scan keeps of the journal's events, as they arrive. An event at or above a
/// remembered folder is kept as it is; any other event inside a remembered folder counts as a
/// change of the innermost such folder, so a folder with a million events is one change; any
/// other event, such as one in a folder made and removed since the last scan, touches no
/// folder the scan would take from its memory, and is dropped. What is kept is bounded by the
/// remembered folders, and touches every folder the events themselves would.
#[cfg(any(target_os = "macos", test))]
pub struct Heard {
    remembered: HashSet<PathBuf>,
    /// The same, sorted: the ones below a directory follow it in one run.
    sorted: Vec<PathBuf>,
    shallow: HashSet<PathBuf>,
    deep: HashSet<PathBuf>,
}
#[cfg(any(target_os = "macos", test))]
impl Heard {
    pub fn new(remembered: impl IntoIterator<Item = PathBuf>) -> Self {
        let remembered: HashSet<PathBuf> = remembered.into_iter().collect();
        let mut sorted: Vec<PathBuf> = remembered.iter().cloned().collect();
        sorted.sort();
        Self {
            remembered,
            sorted,
            shallow: HashSet::new(),
            deep: HashSet::new(),
        }
    }
    /// A directory whose contents changed; `deep` when something below it changed too, unread.
    pub fn hear(&mut self, path: &Path, deep: bool) {
        let kept = if self.holds(path) {
            path
        } else {
            let mut above = path.ancestors();
            let Some(folder) = above.find(|above| self.remembered.contains(*above)) else {
                return;
            };
            folder
        };
        let list = if deep {
            &mut self.deep
        } else {
            &mut self.shallow
        };
        if !list.contains(kept) {
            list.insert(kept.to_path_buf());
        }
    }
    /// A remembered folder lies below `path`.
    fn holds(&self, path: &Path) -> bool {
        let from = self
            .sorted
            .partition_point(|folder| folder.as_path() < path);
        self.sorted
            .get(from)
            .is_some_and(|folder| folder.starts_with(path))
    }
    /// How many changed directories are kept.
    #[cfg(test)]
    pub fn kept(&self) -> usize {
        self.shallow.len() + self.deep.len()
    }
    pub fn changes(self) -> Changes {
        let sorted = |set: HashSet<PathBuf>| {
            let mut list: Vec<PathBuf> = set.into_iter().collect();
            list.sort();
            list
        };
        Changes {
            shallow: sorted(self.shallow),
            deep: sorted(self.deep),
        }
    }
}

#[cfg(target_os = "macos")]
mod journal {
    use super::{Changes, Heard, Mark};
    use std::{
        ffi::{CStr, CString, c_char, c_void},
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
        path::{Path, PathBuf},
        sync::{Arc, Condvar, Mutex, OnceLock},
        thread,
    };

    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    const MUST_SCAN_SUBDIRS: u32 = 0x1;
    const USER_DROPPED: u32 = 0x2;
    const KERNEL_DROPPED: u32 = 0x4;
    const IDS_WRAPPED: u32 = 0x8;
    const HISTORY_DONE: u32 = 0x10;
    const ROOT_CHANGED: u32 = 0x20;

    #[repr(C)]
    struct Context {
        version: isize,
        info: *mut c_void,
        retain: Ref,
        release: Ref,
        describe: Ref,
    }

    type Callback = extern "C" fn(Ref, *mut c_void, usize, *mut c_void, *const u32, *const u64);

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventsGetCurrentEventId() -> u64;
        fn FSEventsCopyUUIDForDevice(device: i32) -> Ref;
        fn FSEventStreamCreate(
            allocator: Ref,
            callback: Callback,
            context: *const Context,
            paths: Ref,
            since: u64,
            latency: f64,
            flags: u32,
        ) -> Ref;
        fn FSEventStreamSetDispatchQueue(stream: Ref, queue: *mut c_void);
        fn FSEventStreamStart(stream: Ref) -> u8;
        fn FSEventStreamFlushSync(stream: Ref);
        fn FSEventStreamStop(stream: Ref);
        fn FSEventStreamInvalidate(stream: Ref);
        fn FSEventStreamRelease(stream: Ref);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeArrayCallBacks: c_void;
        fn CFStringCreateWithBytes(a: Ref, bytes: *const u8, n: isize, enc: u32, ext: u8) -> Ref;
        fn CFArrayCreate(a: Ref, values: *const Ref, n: isize, callbacks: *const c_void) -> Ref;
        fn CFUUIDCreateString(a: Ref, uuid: Ref) -> Ref;
        fn CFStringGetCString(s: Ref, out: *mut c_char, size: isize, enc: u32) -> u8;
        fn CFRelease(object: Ref);
    }

    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attributes: Ref) -> *mut c_void;
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_release(object: *mut c_void);
    }

    struct Replay {
        heard: Heard,
        /// The history up to the moment of listening has arrived.
        done: bool,
        /// The journal cannot vouch for the span.
        broken: bool,
        /// The scan no longer asks.
        abandoned: bool,
    }

    /// What the stream and the scan share.
    struct Listener {
        replay: Mutex<Replay>,
        replayed: Condvar,
        answer: OnceLock<Option<Changes>>,
    }

    extern "C" fn hear(
        _: Ref,
        info: *mut c_void,
        count: usize,
        paths: *mut c_void,
        flags: *const u32,
        _: *const u64,
    ) {
        // The stream is created without CF types: `paths` is an array of C strings. `info`
        // is the listener, which outlives the stream.
        let listener = unsafe { &*(info as *const Listener) };
        let paths = paths as *const *const c_char;
        let Ok(mut replay) = listener.replay.lock() else {
            return;
        };
        for i in 0..count {
            let flag = unsafe { *flags.add(i) };
            if flag & HISTORY_DONE != 0 {
                replay.done = true;
                continue;
            }
            if flag & (IDS_WRAPPED | ROOT_CHANGED) != 0 {
                replay.broken = true;
                continue;
            }
            let raw = unsafe { CStr::from_ptr(*paths.add(i)) };
            let path = Path::new(std::ffi::OsStr::from_bytes(raw.to_bytes()));
            let deep = flag & (MUST_SCAN_SUBDIRS | USER_DROPPED | KERNEL_DROPPED) != 0;
            replay.heard.hear(path, deep);
        }
        if replay.done || replay.broken {
            listener.replayed.notify_all();
        }
    }

    extern "C" fn nothing(_: *mut c_void) {}

    fn volume(home: &Path) -> Option<String> {
        let device = std::fs::metadata(home).ok()?.dev() as i32;
        unsafe {
            let uuid = FSEventsCopyUUIDForDevice(device);
            if uuid.is_null() {
                return None;
            }
            let text = CFUUIDCreateString(std::ptr::null(), uuid);
            CFRelease(uuid);
            let mut out = [0 as c_char; 64];
            let read = CFStringGetCString(text, out.as_mut_ptr(), out.len() as isize, UTF8);
            CFRelease(text);
            (read != 0).then(|| CStr::from_ptr(out.as_ptr()).to_string_lossy().into_owned())
        }
    }

    pub(super) fn mark(home: &Path) -> Option<Mark> {
        Some(Mark {
            volume: volume(home)?,
            event: unsafe { FSEventsGetCurrentEventId() },
        })
    }

    /// The journal replaying its history since a mark on a thread of its own, which nothing
    /// waits for: a replay can take minutes after a busy hour. It stops once this is dropped.
    pub struct Journal(Arc<Listener>);
    impl Journal {
        /// What changed since the mark, once the journal has replayed its history and delivered
        /// everything that happened before it was asked; `None` until then, and for good when it
        /// cannot vouch for the span.
        pub fn answer(&self) -> Option<&Changes> {
            self.0.answer.get()?.as_ref()
        }
    }
    impl Drop for Journal {
        fn drop(&mut self) {
            if let Ok(mut replay) = self.0.replay.lock() {
                replay.abandoned = true;
            }
            self.0.replayed.notify_all();
        }
    }

    /// Starts the replay of the journal since `mark` for the folders under `roots`; the
    /// listener keeps what `heard` keeps of it.
    pub(super) fn listen(
        mark: &Mark,
        home: &Path,
        roots: &[PathBuf],
        heard: Heard,
    ) -> Option<Journal> {
        if roots.is_empty() || volume(home).as_deref() != Some(&mark.volume) {
            return None;
        }
        let listener = Arc::new(Listener {
            replay: Mutex::new(Replay {
                heard,
                done: false,
                broken: false,
                abandoned: false,
            }),
            replayed: Condvar::new(),
            answer: OnceLock::new(),
        });
        let (shared, roots, since) = (Arc::clone(&listener), roots.to_vec(), mark.event);
        thread::spawn(move || {
            let _ = shared.answer.set(replay(&shared, &roots, since));
        });
        Some(Journal(listener))
    }

    /// Replays the journal into the listener; what changed, or `None` without an answer.
    fn replay(listener: &Listener, roots: &[PathBuf], since: u64) -> Option<Changes> {
        let label = CString::new("dev.qtclean.changes").ok()?;
        unsafe {
            let names: Vec<Ref> = roots
                .iter()
                .map(|root| {
                    let bytes = root.as_os_str().as_bytes();
                    CFStringCreateWithBytes(
                        std::ptr::null(),
                        bytes.as_ptr(),
                        bytes.len() as isize,
                        UTF8,
                        0,
                    )
                })
                .collect();
            let valid = names.iter().all(|name| !name.is_null());
            let watched = CFArrayCreate(
                std::ptr::null(),
                names.as_ptr(),
                names.len() as isize,
                &raw const kCFTypeArrayCallBacks,
            );
            for name in &names {
                if !name.is_null() {
                    CFRelease(*name);
                }
            }
            let context = Context {
                version: 0,
                info: (&raw const *listener) as *mut c_void,
                retain: std::ptr::null(),
                release: std::ptr::null(),
                describe: std::ptr::null(),
            };
            let stream = if valid && !watched.is_null() {
                FSEventStreamCreate(std::ptr::null(), hear, &context, watched, since, 0.0, 0)
            } else {
                std::ptr::null()
            };
            if !watched.is_null() {
                CFRelease(watched);
            }
            if stream.is_null() {
                return None;
            }
            let queue = dispatch_queue_create(label.as_ptr(), std::ptr::null());
            FSEventStreamSetDispatchQueue(stream, queue);
            let mut replayed = false;
            if FSEventStreamStart(stream) != 0 {
                if let Ok(replay) = listener.replay.lock() {
                    let waited = listener.replayed.wait_while(replay, |replay| {
                        !replay.done && !replay.broken && !replay.abandoned
                    });
                    replayed = waited.is_ok_and(|replay| replay.done && !replay.abandoned);
                }
                if replayed {
                    // What happened in the last moments is not in the stored history yet.
                    FSEventStreamFlushSync(stream);
                }
                FSEventStreamStop(stream);
            }
            FSEventStreamInvalidate(stream);
            // Nothing may still run on the queue when the listener goes.
            dispatch_sync_f(queue, std::ptr::null_mut(), nothing);
            FSEventStreamRelease(stream);
            dispatch_release(queue);
            let mut replay = listener.replay.lock().ok()?;
            let heard = std::mem::replace(&mut replay.heard, Heard::new([]));
            (replayed && !replay.broken).then(|| heard.changes())
        }
    }
}

/// The current point of the journal, to be kept with what was measured now.
pub fn mark(home: &Path) -> Option<Mark> {
    #[cfg(target_os = "macos")]
    return journal::mark(home);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = home;
        None
    }
}

/// The journal's replay of what changed under `roots` after `mark`, as `heard` keeps it.
#[cfg(target_os = "macos")]
pub use journal::Journal;
/// Without a journal there is nothing to listen to.
#[cfg(not(target_os = "macos"))]
pub enum Journal {}
#[cfg(not(target_os = "macos"))]
impl Journal {
    pub fn answer(&self) -> Option<&Changes> {
        match *self {}
    }
}

/// Starts listening to the journal since `mark` for the folders under `roots`, keeping what
/// touches the `remembered` ones, or `None` when it cannot vouch for that span.
pub fn listen(
    mark: &Mark,
    home: &Path,
    roots: &[PathBuf],
    remembered: impl IntoIterator<Item = PathBuf>,
) -> Option<Journal> {
    #[cfg(target_os = "macos")]
    return journal::listen(mark, home, roots, Heard::new(remembered));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (mark, home, roots, remembered.into_iter());
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_touched_by_changes_inside_at_its_entry_and_by_unread_ones_above() {
        let changes = Changes {
            shallow: vec![
                "/w/other".into(),
                "/w/app/node_modules/pad".into(),
                "/w/app/node_modules/pad".into(),
            ],
            deep: vec!["/w/deep".into()],
        }
        .settled();
        assert!(changes.touch(Path::new("/w/app/node_modules")));
        // `/w/other` lost or gained a child: a folder directly in it may be gone.
        assert!(changes.touch(Path::new("/w/other/target")));
        assert!(!changes.touch(Path::new("/w/other/target/debug")));
        assert!(changes.touch(Path::new("/w/deep/a/b/.next")));
        assert!(!changes.touch(Path::new("/w/app/target")));
        // A sibling whose name only begins the same way is another folder.
        assert!(!changes.touch(Path::new("/w/app/node")));
        assert!(!changes.touch(Path::new("/w/deeper")));
        assert!(!Changes::default().touch(Path::new("/w/app")));
    }

    /// What a scan keeps of the events touches every remembered folder the events themselves
    /// touch, nested ones too, and keeps nothing of the events that touch none.
    #[test]
    fn what_is_kept_of_the_events_touches_every_remembered_folder_they_touch() {
        let remembered = [
            "/w/app",
            "/w/app/node_modules",
            "/w/app/node_modules/pad/dist",
        ];
        let events = [
            ("/w/app/node_modules/pad", false),
            ("/w/app/node_modules/pad/dist/esm", false),
            ("/w/app/node_modules/left/lib", true),
            ("/w/app/src/deep/er", true),
            ("/w", false),
            ("/w/gone/a/b", true),
            ("/w/apple/x", false),
        ];
        let mut all = Changes::default();
        let mut heard = Heard::new(remembered.map(PathBuf::from));
        for (path, deep) in events {
            let list = if deep {
                &mut all.deep
            } else {
                &mut all.shallow
            };
            list.push(path.into());
            heard.hear(Path::new(path), deep);
        }
        let (all, kept) = (all.settled(), heard.changes());
        for folder in remembered.map(Path::new) {
            assert!(
                !all.touch(folder) || kept.touch(folder),
                "{folder:?}: {kept:?}"
            );
        }
        assert!(kept.touch(Path::new("/w/app/node_modules/pad/dist")));
        let mut quiet = Heard::new([PathBuf::from("/w/app/node_modules")]);
        quiet.hear(Path::new("/w/gone/a/b"), true);
        quiet.hear(Path::new("/w/apple/x"), false);
        assert_eq!(quiet.kept(), 0);
    }

    /// The journal's answer, waited for as no scan does.
    #[cfg(target_os = "macos")]
    fn answered(journal: &Journal) -> &Changes {
        for _ in 0..200 {
            if let Some(changes) = journal.answer() {
                return changes;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("no history since the mark in ten seconds")
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_journal_names_what_changed_after_a_mark_and_nothing_else() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let (quiet, busy) = (root.join("quiet/cache"), root.join("busy/cache"));
        std::fs::create_dir_all(&quiet).unwrap();
        std::fs::create_dir_all(&busy).unwrap();
        // The journal stores what it heard a moment later.
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let mark = mark(&root).expect("a volume with a journal");
        std::fs::write(busy.join("new.bin"), b"x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let roots = std::slice::from_ref(&root);
        let remembered = [quiet.clone(), busy.clone()];
        let journal = listen(&mark, &root, roots, remembered).expect("a journal to listen to");
        let changes = answered(&journal);
        assert!(changes.touch(&busy), "{changes:?}");
        assert!(!changes.touch(&quiet), "{changes:?}");
        // Another journal, or a span it cannot vouch for, is no answer at all.
        let foreign = Mark {
            volume: "0".into(),
            ..mark
        };
        assert!(listen(&foreign, &root, roots, []).is_none());
    }
}
