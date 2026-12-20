//! The macOS walk. `getattrlistbulk` returns a whole directory with its sizes in a few calls,
//! where walkdir asks about every entry separately, and the directories of all groups go
//! through one stack that every core takes from. The answer must equal that of
//! `portable::measure_group`; a group this walk cannot answer exactly is measured again there.
//! The search for files in `search` reads directories and shares the cores the same way.
use super::{Bounds, Measured};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::Instant,
};

/// Absent from libc: `<sys/attr.h>` and `enum vtype` in `<sys/vnode.h>`.
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
pub(super) const VREG: u32 = 1;
pub(super) const VDIR: u32 = 2;

struct Member {
    /// The closest finding around this one in the same walk.
    outer: Option<usize>,
    reached: AtomicBool,
    partial: AtomicBool,
    bytes: AtomicU64,
    links: Mutex<HashSet<(u64, u64)>>,
}

struct Group<'a> {
    index: HashMap<&'a Path, usize>,
    /// Only these directories compare their entries with the index.
    parents: HashSet<&'a Path>,
    device: u64,
    cap: usize,
    entries: AtomicUsize,
    /// Set when only the order of walkdir gives the answer: past the cap or after a listing
    /// that broke off halfway.
    again: AtomicBool,
    /// Folders the walk does not enter, and the directories that hold them.
    skipped: HashSet<&'a Path>,
    holding: HashSet<&'a Path>,
    /// The walk lists no directory after this moment, nor once the caller spares the group
    /// by its outermost folder…
    until: Option<Instant>,
    outer: &'a Path,
    spared: Option<&'a (dyn Fn(&Path) -> bool + Sync)>,
    /// …and says that it stopped short.
    late: AtomicBool,
}
impl Group<'_> {
    /// Counts entries the way walkdir does, a failed directory included.
    fn count(&self, entries: usize) {
        if self.entries.fetch_add(entries, Relaxed) + entries > self.cap {
            self.again.store(true, Relaxed);
        }
    }
}

struct Task {
    group: usize,
    dir: PathBuf,
    /// The innermost finding that contains `dir`.
    head: Option<usize>,
}

struct Queue<T> {
    tasks: Vec<T>,
    workers: usize,
    idle: usize,
    done: bool,
}

struct Pool<T> {
    queue: Mutex<Queue<T>>,
    wake: Condvar,
    limit: usize,
}

struct Walk<'a> {
    groups: Vec<Group<'a>>,
    members: Vec<Member>,
}

/// The attributes of one listed entry, when the kernel sent all of them.
pub(super) struct Facts {
    pub(super) kind: u32,
    pub(super) node: u64,
    pub(super) links: u32,
    /// On disk, in the whole 512-byte blocks that stat reports for the same allocation.
    pub(super) bytes: u64,
    /// The length of the content, when it was asked for.
    pub(super) length: u64,
}

fn word(entry: &[u8], at: &mut usize) -> u32 {
    *at += 4;
    u32::from_ne_bytes(entry[*at - 4..*at].try_into().unwrap())
}
fn long(entry: &[u8], at: &mut usize) -> u64 {
    *at += 8;
    u64::from_ne_bytes(entry[*at - 8..*at].try_into().unwrap())
}

/// The layout from getattrlist(2): the length, the set of attributes that follow, then those
/// attributes in the order of their bits, each on a 4-byte boundary. The error comes right
/// after the set, and the name is stored at an offset from its own reference.
fn parse(entry: &[u8], length: bool) -> (Option<&[u8]>, Option<Facts>) {
    let mut at = 4;
    let [common, _, dir, file, _] = std::array::from_fn(|_| word(entry, &mut at));
    let failed = common & ATTR_CMN_ERROR != 0 && word(entry, &mut at) != 0;
    let name = (common & libc::ATTR_CMN_NAME != 0).then(|| {
        let reference = at;
        let start = reference.wrapping_add_signed(word(entry, &mut at) as i32 as isize);
        // The size includes the terminating zero.
        let size = word(entry, &mut at) as usize;
        &entry[start..start + size.saturating_sub(1)]
    });
    let kind = (common & libc::ATTR_CMN_OBJTYPE != 0).then(|| word(entry, &mut at));
    let node = (common & libc::ATTR_CMN_FILEID != 0).then(|| long(entry, &mut at));
    let mount = (dir & libc::ATTR_DIR_MOUNTSTATUS != 0).then(|| word(entry, &mut at));
    let folder = (dir & libc::ATTR_DIR_ALLOCSIZE != 0).then(|| long(entry, &mut at));
    let links = (file & libc::ATTR_FILE_LINKCOUNT != 0).then(|| word(entry, &mut at));
    let data = (file & libc::ATTR_FILE_ALLOCSIZE != 0).then(|| long(entry, &mut at));
    let content = (file & libc::ATTR_FILE_DATALENGTH != 0).then(|| long(entry, &mut at));
    let facts = || {
        // A mount point is listed as the folder underneath it, while lstat describes what is
        // mounted there.
        let (links, bytes, content) = match kind? {
            VDIR => (1, folder.filter(|_| mount == Some(0))?, Some(0)),
            _ => (links?, data?, content),
        };
        Some(Facts {
            kind: kind?,
            node: node?,
            links,
            bytes: bytes.next_multiple_of(512),
            length: if length { content? } else { 0 },
        })
    };
    (name, if failed { None } else { facts() })
}

/// How the reading of one directory ended.
pub(super) enum End {
    Whole,
    /// It could not be opened.
    Closed,
    /// The listing broke off halfway, after some entries were handed out.
    Broken,
    /// `stop` ended it before the last entry.
    Stopped,
}
/// A listing asks whether to go on after this many entries: one folder may hold more than a
/// deadline leaves time to list.
const ASKED: usize = 1024;

/// Hands `each` the name of every entry of `dir` and, when the system sent all of them, its
/// attributes; `length` asks for the length of the content as well. An entry without
/// attributes has to be asked about by its path, the way walkdir does it. Every `ASKED`
/// entries it ends when `stop` says so.
pub(super) fn list(
    dir: &Path,
    length: bool,
    buffer: &mut [u8],
    stop: impl Fn() -> bool,
    mut each: impl FnMut(&[u8], Option<Facts>),
) -> End {
    let mut handed = 0usize;
    let mut enough = || {
        handed += 1;
        handed.is_multiple_of(ASKED) && stop()
    };
    let Ok(open) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY)
        .open(dir)
    else {
        return End::Closed;
    };
    let content = if length {
        libc::ATTR_FILE_DATALENGTH
    } else {
        0
    };
    let mut request = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | libc::ATTR_CMN_NAME
            | ATTR_CMN_ERROR
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_FILEID,
        volattr: 0,
        dirattr: libc::ATTR_DIR_MOUNTSTATUS | libc::ATTR_DIR_ALLOCSIZE,
        fileattr: libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE | content,
        forkattr: 0,
    };
    // walkdir names every entry by its whole path, and a system call takes only so much:
    // longer names go to lstat, which fails for them as it did there.
    let room = (libc::PATH_MAX as usize).saturating_sub(dir.as_os_str().len() + 2);
    let mut started = false;
    loop {
        let count = unsafe {
            libc::getattrlistbulk(
                open.as_raw_fd(),
                (&raw mut request).cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            )
        };
        if count < 0 && !started {
            // A directory that may be read but not searched is refused here, while readdir
            // still names its entries.
            let Ok(entries) = fs::read_dir(dir) else {
                return End::Closed;
            };
            for entry in entries {
                match entry {
                    Ok(e) => each(e.file_name().as_bytes(), None),
                    Err(_) => return End::Broken,
                }
                if enough() {
                    return End::Stopped;
                }
            }
            return End::Whole;
        }
        match count {
            0 => return End::Whole,
            ..0 => return End::Broken,
            _ => started = true,
        }
        let mut rest = &buffer[..];
        for _ in 0..count {
            let (entry, next) = rest.split_at(word(rest, &mut 0) as usize);
            rest = next;
            let (Some(name), facts) = parse(entry, length) else {
                return End::Broken;
            };
            each(name, facts.filter(|_| name.len() < room));
            if enough() {
                return End::Stopped;
            }
        }
    }
}

impl Walk<'_> {
    fn enter(&self, group: &Group, path: &Path, head: Option<usize>) -> Option<usize> {
        let Some(&member) = group.index.get(path) else {
            return head;
        };
        self.members[member].reached.store(true, Relaxed);
        Some(member)
    }
    /// A hard link counts once inside each finding around it.
    fn add(&self, mut head: Option<usize>, link: Option<(u64, u64)>, bytes: u64) {
        while let Some(member) = head.map(|i| &self.members[i]) {
            if link.is_none_or(|key| member.links.lock().unwrap().insert(key)) {
                member.bytes.fetch_add(bytes, Relaxed);
            }
            head = member.outer;
        }
    }
    fn fail(&self, mut head: Option<usize>) {
        while let Some(member) = head.map(|i| &self.members[i]) {
            member.partial.store(true, Relaxed);
            head = member.outer;
        }
    }
    /// One entry the way walkdir measures it: lstat for the size, stat to stay on the device.
    fn stat(&self, id: usize, path: PathBuf, head: Option<usize>, found: &mut Vec<Task>) {
        let group = &self.groups[id];
        if group.skipped.contains(path.as_path()) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return self.fail(head);
        };
        let mut below = false;
        if meta.is_dir() {
            match fs::metadata(&path) {
                Ok(real) => below = real.dev() == group.device,
                Err(_) => return self.fail(head),
            }
        }
        let head = self.enter(group, &path, head);
        let link = (meta.is_file() && meta.nlink() > 1).then(|| (meta.dev(), meta.ino()));
        self.add(head, link, meta.blocks().saturating_mul(512));
        if below {
            found.push(Task {
                group: id,
                dir: path,
                head,
            });
        }
    }
    /// Counts one directory and returns the directories inside it.
    fn list(&self, task: &Task, buffer: &mut [u8]) -> Vec<Task> {
        let group = &self.groups[task.group];
        let mut found = Vec::new();
        if group.again.load(Relaxed) {
            return found;
        }
        if group.until.is_some_and(|until| Instant::now() >= until)
            || group.spared.is_some_and(|spared| spared(group.outer))
        {
            group.late.store(true, Relaxed);
            return found;
        }
        let compare = group.parents.contains(task.dir.as_path());
        let holding = group.holding.contains(task.dir.as_path());
        let (mut plain, mut entries) = (0u64, 0);
        let late = || group.until.is_some_and(|until| Instant::now() >= until);
        let end = list(&task.dir, false, buffer, late, |name, facts| {
            let path = || task.dir.join(OsStr::from_bytes(name));
            // Not entered, and not counted toward the cap, as walkdir does not count it.
            if holding && group.skipped.contains(path().as_path()) {
                return;
            }
            entries += 1;
            let Some(facts) = facts else {
                return self.stat(task.group, path(), task.head, &mut found);
            };
            let head = if compare {
                self.enter(group, &path(), task.head)
            } else {
                task.head
            };
            // Everything listed with its attributes is on the device of its directory.
            let link =
                (facts.kind == VREG && facts.links > 1).then_some((group.device, facts.node));
            if link.is_none() && head == task.head {
                plain = plain.saturating_add(facts.bytes);
            } else {
                self.add(head, link, facts.bytes);
            }
            if facts.kind == VDIR {
                found.push(Task {
                    group: task.group,
                    dir: path(),
                    head,
                });
            }
        });
        match end {
            End::Whole => group.count(entries),
            End::Closed => {
                group.count(1);
                self.fail(task.head);
            }
            End::Broken => group.again.store(true, Relaxed),
            End::Stopped => group.late.store(true, Relaxed),
        }
        self.add(task.head, None, plain);
        found
    }
}

impl<T: Send> Pool<T> {
    /// Takes directories from the shared stack until every worker has run out of them. The
    /// last one added goes first, so the walk stays close to depth-first and the stack short.
    fn work<'scope>(
        &'scope self,
        scope: &'scope thread::Scope<'scope, '_>,
        list: &'scope (impl Fn(&T, &mut [u8]) -> Vec<T> + Sync),
    ) {
        let mut buffer = vec![0u8; 64 * 1024];
        let mut queue = self.queue.lock().unwrap();
        while !queue.done {
            let Some(task) = queue.tasks.pop() else {
                if queue.idle + 1 == queue.workers {
                    // Nobody is listing, so nothing more can arrive.
                    queue.done = true;
                    self.wake.notify_all();
                } else {
                    queue.idle += 1;
                    queue = self.wake.wait(queue).unwrap();
                    queue.idle -= 1;
                }
                continue;
            };
            drop(queue);
            let found = list(&task, &mut buffer);
            queue = self.queue.lock().unwrap();
            queue.tasks.extend(found);
            // This worker takes one directory next; the others go to idle or new workers.
            let spare = queue.tasks.len().saturating_sub(1);
            for _ in 0..spare.min(queue.idle) {
                self.wake.notify_one();
            }
            for _ in 0..(spare.saturating_sub(queue.idle)).min(self.limit - queue.workers) {
                queue.workers += 1;
                scope.spawn(move || self.work(scope, list));
            }
        }
    }
}

/// Runs `list` for every directory in `tasks` and for the directories it returns, on all
/// cores. Workers start only while directories are waiting.
pub(super) fn run<T: Send>(tasks: Vec<T>, list: impl Fn(&T, &mut [u8]) -> Vec<T> + Sync) {
    let pool = Pool {
        queue: Mutex::new(Queue {
            tasks,
            workers: 1,
            idle: 0,
            done: false,
        }),
        wake: Condvar::new(),
        limit: thread::available_parallelism().map_or(1, |n| n.get()),
    };
    thread::scope(|scope| pool.work(scope, &list));
}

pub(super) fn measure<'a>(
    jobs: &[(&Path, &[&'a Path])],
    cap: usize,
) -> Vec<(&'a Path, (u64, bool))> {
    let measured = measure_within(jobs, cap, &Bounds::default()).into_iter();
    measured.flatten().flatten().collect()
}
/// `measure` within `bounds`: each group's sizes, or `None` for a group whose walk had not ended
/// by their moment.
pub(super) fn measure_within<'a>(
    jobs: &[(&Path, &[&'a Path])],
    cap: usize,
    bounds: &Bounds,
) -> Vec<Option<Measured<'a>>> {
    let measured = measure_cut(jobs, cap, bounds).into_iter();
    measured
        .map(|(sizes, late)| (!late).then_some(sizes))
        .collect()
}
/// `measure` within `bounds`: each group's sizes, and whether its walk stopped short of them, at
/// the moment of the bounds or once they spared it; then they are what it counted by then.
pub(super) fn measure_cut<'a>(
    jobs: &[(&Path, &[&'a Path])],
    cap: usize,
    bounds: &Bounds,
) -> Vec<(Measured<'a>, bool)> {
    let skipped: HashSet<&Path> = bounds.skipped.iter().map(PathBuf::as_path).collect();
    let holding: HashSet<&Path> = skipped.iter().filter_map(|path| path.parent()).collect();
    let mut members = Vec::new();
    let groups: Vec<_> = jobs
        .iter()
        .map(|(outer, paths)| {
            // A path listed twice is measured under its last position, as walkdir does.
            let index: HashMap<_, _> = paths.iter().copied().zip(members.len()..).collect();
            members.extend(paths.iter().map(|path| {
                Member {
                    outer: path
                        .ancestors()
                        .skip(1)
                        .take_while(|a| a.starts_with(outer))
                        .find_map(|a| index.get(a).copied()),
                    reached: AtomicBool::new(false),
                    partial: AtomicBool::new(false),
                    bytes: AtomicU64::new(0),
                    links: Mutex::default(),
                }
            }));
            let device = fs::metadata(outer).map(|m| m.dev());
            Group {
                index,
                parents: paths
                    .iter()
                    .filter(|p| p != &outer)
                    .filter_map(|p| p.parent())
                    .collect(),
                again: AtomicBool::new(device.is_err()),
                device: device.unwrap_or_default(),
                cap,
                entries: AtomicUsize::new(0),
                skipped: skipped.clone(),
                holding: holding.clone(),
                until: bounds.until,
                outer,
                spared: bounds.spared,
                late: AtomicBool::new(false),
            }
        })
        .collect();
    let walk = Walk { groups, members };
    let mut tasks = Vec::new();
    for (id, (outer, _)) in jobs.iter().enumerate() {
        if !walk.groups[id].again.load(Relaxed) {
            walk.groups[id].count(1);
            walk.stat(id, outer.to_path_buf(), None, &mut tasks);
        }
    }
    run(tasks, |task, buffer| walk.list(task, buffer));
    let mut rest = walk.members.as_slice();
    let mut usage = Vec::with_capacity(jobs.len());
    for ((outer, paths), group) in jobs.iter().zip(&walk.groups) {
        let (own, others) = rest.split_at(paths.len());
        rest = others;
        let late = group.late.load(Relaxed);
        if group.again.load(Relaxed) && !late {
            usage.push(super::portable::walk(outer, paths, cap, bounds));
            continue;
        }
        let sizes = paths.iter().zip(own).map(|(path, member)| {
            let seen = member.reached.load(Relaxed);
            let size = (member.bytes.load(Relaxed), member.partial.load(Relaxed));
            (*path, if seen { size } else { (0, true) })
        });
        usage.push((sizes.collect(), late));
    }
    usage
}
