//! What changed on disk since an earlier inventory. macOS keeps a journal of changed
//! directories for every volume (FSEvents); asking it costs milliseconds, where measuring the
//! same folders again costs most of a minute. Any doubt about the journal answers `None`,
//! and the caller measures everything.
use serde::{Deserialize, Serialize};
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
    #[cfg(any(target_os = "macos", test))]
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

#[cfg(target_os = "macos")]
mod journal {
    use super::{Changes, Mark};
    use std::{
        ffi::{CStr, CString, c_char, c_void},
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
        path::{Path, PathBuf},
        sync::{Condvar, Mutex},
        time::Duration,
    };

    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    const MUST_SCAN_SUBDIRS: u32 = 0x1;
    const USER_DROPPED: u32 = 0x2;
    const KERNEL_DROPPED: u32 = 0x4;
    const IDS_WRAPPED: u32 = 0x8;
    const HISTORY_DONE: u32 = 0x10;
    const ROOT_CHANGED: u32 = 0x20;
    /// The replay of a day's history arrives well within this. Past it the journal is not
    /// answering and the caller measures everything.
    const PATIENCE: Duration = Duration::from_secs(10);
    /// More changed directories than this is cheaper to measure anew than to sort out.
    const HEARD: usize = 400_000;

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

    #[derive(Default)]
    struct Heard {
        changes: Changes,
        done: bool,
        broken: bool,
    }

    struct Listener {
        heard: Mutex<Heard>,
        replayed: Condvar,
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
        let Ok(mut heard) = listener.heard.lock() else {
            return;
        };
        for i in 0..count {
            let flag = unsafe { *flags.add(i) };
            if flag & HISTORY_DONE != 0 {
                heard.done = true;
                continue;
            }
            if flag & (IDS_WRAPPED | ROOT_CHANGED) != 0
                || heard.changes.shallow.len() + heard.changes.deep.len() >= HEARD
            {
                heard.broken = true;
                continue;
            }
            let raw = unsafe { CStr::from_ptr(*paths.add(i)) };
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(raw.to_bytes()));
            if flag & (MUST_SCAN_SUBDIRS | USER_DROPPED | KERNEL_DROPPED) != 0 {
                heard.changes.deep.push(path);
            } else {
                heard.changes.shallow.push(path);
            }
        }
        if heard.done {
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

    pub(super) fn since(mark: &Mark, home: &Path, roots: &[PathBuf]) -> Option<Changes> {
        if roots.is_empty() || volume(home).as_deref() != Some(&mark.volume) {
            return None;
        }
        let listener = Box::new(Listener {
            heard: Mutex::new(Heard::default()),
            replayed: Condvar::new(),
        });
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
                FSEventStreamCreate(
                    std::ptr::null(),
                    hear,
                    &context,
                    watched,
                    mark.event,
                    0.0,
                    0,
                )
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
            let started = FSEventStreamStart(stream) != 0;
            let mut replayed = false;
            if started {
                if let Ok(heard) = listener.heard.lock() {
                    replayed = listener
                        .replayed
                        .wait_timeout_while(heard, PATIENCE, |heard| !heard.done)
                        .is_ok_and(|(heard, _)| heard.done);
                }
                // What happened in the last moments is not in the stored history yet.
                FSEventStreamFlushSync(stream);
                FSEventStreamStop(stream);
            }
            FSEventStreamInvalidate(stream);
            // Nothing may still run on the queue when the listener goes.
            dispatch_sync_f(queue, std::ptr::null_mut(), nothing);
            FSEventStreamRelease(stream);
            dispatch_release(queue);
            let Listener { heard, .. } = *listener;
            let heard = heard.into_inner().ok()?;
            (replayed && !heard.broken).then(|| heard.changes.settled())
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

/// Directories under `roots` that changed after `mark`, or `None` when the journal cannot
/// vouch for that span.
pub fn since(mark: &Mark, home: &Path, roots: &[PathBuf]) -> Option<Changes> {
    #[cfg(target_os = "macos")]
    return journal::since(mark, home, roots);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (mark, home, roots);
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
        let changes =
            since(&mark, &root, std::slice::from_ref(&root)).expect("history since the mark");
        assert!(changes.touch(&busy), "{changes:?}");
        assert!(!changes.touch(&quiet), "{changes:?}");
        // Another journal, or a span it cannot vouch for, is no answer at all.
        let foreign = Mark {
            volume: "0".into(),
            ..mark
        };
        assert!(since(&foreign, &root, std::slice::from_ref(&root)).is_none());
    }
}
