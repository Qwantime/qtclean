use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub struct Reply {
    tool: String,
    code: Option<i32>,
    bytes: Vec<u8>,
}
impl Reply {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
    pub(crate) fn code(&self) -> Option<i32> {
        self.code
    }
    pub fn output(self) -> io::Result<Vec<u8>> {
        match self.code {
            Some(0) => Ok(self.bytes),
            Some(code) => Err(io::Error::other(format!(
                "{} завершился с кодом {code}",
                self.tool
            ))),
            None => Err(io::Error::other(format!("{} был прерван", self.tool))),
        }
    }
}

/// All clients collect bounded evidence. Never read user input or invoke a shell.
pub fn command(
    tool: &str,
    args: &[&str],
    cwd: Option<&Path>,
    seconds: u64,
    cap: usize,
) -> io::Result<Reply> {
    let mut proc = Command::new(tool);
    let path = if cfg!(target_os = "macos") {
        OsString::from(
            "/usr/bin:/usr/sbin:/bin:/sbin:/opt/homebrew/bin:/usr/local/bin:/Applications/Docker.app/Contents/Resources/bin",
        )
    } else {
        std::env::var_os("PATH").unwrap_or_default()
    };
    proc.args(args)
        .env_clear()
        .env("PATH", path)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = std::env::home_dir() {
        proc.env("HOME", home);
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        proc.env("SystemRoot", root);
    }
    if let Some(cwd) = cwd {
        proc.current_dir(cwd);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        proc.process_group(0);
    }
    let mut child = proc.spawn()?;
    let mut pipe = child.stdout.take().unwrap();
    let id = child.id();
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        let mut out = Vec::new();
        let read = pipe.by_ref().take(cap as u64 + 1).read_to_end(&mut out);
        // A tool that printed too much fails on its next write instead of blocking.
        drop(pipe);
        exited(id);
        let _ = done.send(match read {
            Ok(_) if out.len() > cap => Err(io::Error::other("ответ превысил лимит")),
            Ok(_) => Ok(out),
            Err(e) => Err(e),
        });
    });
    // The reply arrives once the output has closed and the tool has exited. Only this thread
    // signals and collects the child, so the signal cannot reach a reused process id.
    let Ok(bytes) = finished.recv_timeout(Duration::from_secs(seconds)) else {
        #[cfg(unix)]
        // Only signal the private group created for this invocation.
        unsafe {
            libc::kill(-(id as i32), libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("{tool} не ответил за {seconds} с"),
        ));
    };
    Ok(Reply {
        tool: tool.into(),
        code: child.wait()?.code(),
        bytes: bytes?,
    })
}

/// Blocks until the child exits and leaves it for `Child::wait`, which keeps its id reserved.
/// Without this call, on other systems, a tool that closes its output and lingers is waited
/// for past the deadline.
fn exited(id: u32) {
    #[cfg(unix)]
    {
        let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::uninit();
        let leave = libc::WEXITED | libc::WNOWAIT;
        while unsafe { libc::waitid(libc::P_PID, id, info.as_mut_ptr(), leave) } == -1
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }
    #[cfg(not(unix))]
    let _ = id;
}

/// Spread `work` over the cores and return the results in the order of `items`.
pub(crate) fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = thread::available_parallelism().map_or(1, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(items.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut part = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            return part;
                        };
                        part.push((i, work(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, result)| result).collect()
}

pub fn git(cwd: &Path, args: &[&str]) -> io::Result<Reply> {
    let mut opts = vec![
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        "core.hooksPath=/dev/null",
    ];
    opts.extend_from_slice(args);
    command("git", &opts, Some(cwd), 12, 32 * 1024 * 1024)
}

/// In the C locale lsof prints a byte outside printable ASCII as `\xNN` and a backslash as
/// `\\`. Without decoding, a path with non-Latin letters would never match.
fn unescape(name: &[u8]) -> Vec<u8> {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(name.len());
    let mut rest = name;
    while let Some((&first, tail)) = rest.split_first() {
        match (first, tail) {
            (b'\\', [b'x', high, low, more @ ..]) if hex(*high).zip(hex(*low)).is_some() => {
                out.push(hex(*high).unwrap_or(0) << 4 | hex(*low).unwrap_or(0));
                rest = more;
            }
            (b'\\', [b'\\', more @ ..]) => {
                out.push(b'\\');
                rest = more;
            }
            _ => {
                out.push(first);
                rest = tail;
            }
        }
    }
    out
}

/// One process of `lsof -F0pcRn` output: its parent, its name and what it holds (open and
/// mapped files and its working directory).
#[cfg(unix)]
struct Process {
    parent: u32,
    command: String,
    paths: Vec<PathBuf>,
}

#[cfg(unix)]
fn processes(listing: &[u8]) -> std::collections::BTreeMap<u32, Process> {
    use std::os::unix::ffi::OsStrExt;
    let mut found = std::collections::BTreeMap::new();
    let mut current = None;
    for field in listing.split(|b| *b == 0) {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        let number = |digits: &[u8]| std::str::from_utf8(digits).ok()?.parse::<u32>().ok();
        match field.split_first() {
            Some((b'p', pid)) => {
                current = number(pid);
                if let Some(pid) = current {
                    found.insert(
                        pid,
                        Process {
                            parent: 0,
                            command: String::new(),
                            paths: vec![],
                        },
                    );
                }
            }
            Some((b'R', parent)) => {
                if let Some(process) = current.and_then(|pid| found.get_mut(&pid)) {
                    process.parent = number(parent).unwrap_or(0);
                }
            }
            Some((b'c', name)) => {
                if let Some(process) = current.and_then(|pid| found.get_mut(&pid)) {
                    process.command = String::from_utf8_lossy(&unescape(name)).into_owned();
                }
            }
            Some((b'n', name)) => {
                let path = unescape(name);
                if let Some(process) = current.and_then(|pid| found.get_mut(&pid))
                    && path.starts_with(b"/")
                {
                    process
                        .paths
                        .push(PathBuf::from(std::ffi::OsStr::from_bytes(&path)));
                }
            }
            _ => {}
        }
    }
    found
}

/// The parent of a process and its name, from the kernel. lsof leaves out protected
/// programs, such as the `/usr/bin/git` of the Command Line Tools, which runs the real `git`
/// as its child when the environment is cleared, as the engine clears it.
#[cfg(target_os = "macos")]
fn kin(pid: u32) -> Option<(u32, String)> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let read = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if read == size {
        let name = unsafe { std::ffi::CStr::from_ptr(info.pbi_comm.as_ptr()) };
        return Some((info.pbi_ppid, name.to_string_lossy().into_owned()));
    }
    // A protected process does not answer this call. `ps` reads the process table instead.
    let pid = pid.to_string();
    let answer = command("ps", &["-o", "ppid=,comm=", "-p", &pid], None, 4, 4096).ok()?;
    let line = String::from_utf8(answer.output().ok()?).ok()?;
    let (parent, path) = line.trim().split_once(char::is_whitespace)?;
    let name = Path::new(path.trim())
        .file_name()?
        .to_string_lossy()
        .into_owned();
    Some((parent.parse().ok()?, name))
}
#[cfg(all(unix, not(target_os = "macos")))]
fn kin(_: u32) -> Option<(u32, String)> {
    None
}

/// The processes that use something: every one but the engine and the tools it started.
/// Two calls of the engine at once, such as the minutely check and a move the owner
/// confirmed, would otherwise each find the other's `git` in the project and refuse it.
/// `engine` is the name this program runs under; `kin` answers for a process lsof left out.
/// A tool's launcher of the same name counts as the tool. Anything the agent started, a
/// grandchild of the engine under another name, still counts.
#[cfg(unix)]
fn users(
    listing: &[u8],
    engine: &str,
    kin: &dyn Fn(u32) -> Option<(u32, String)>,
) -> Vec<(u32, Process)> {
    let mut all = processes(listing);
    let about = |pid: u32| {
        all.get(&pid)
            .map(|process| (process.parent, process.command.clone()))
            .or_else(|| kin(pid))
    };
    let theirs: Vec<u32> = all
        .iter()
        .filter(|(_, process)| {
            if process.command == engine {
                return false;
            }
            let Some((grandparent, parent)) = about(process.parent) else {
                return true;
            };
            let launched = parent == process.command
                && about(grandparent).is_some_and(|(_, name)| name == engine);
            parent != engine && !launched
        })
        .map(|(pid, _)| *pid)
        .collect();
    theirs
        .into_iter()
        .filter_map(|pid| all.remove(&pid).map(|process| (pid, process)))
        .collect()
}

/// The name of this program as the process list shows it.
#[cfg(unix)]
fn engine() -> String {
    let name = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    shown_as(name)
}

/// Linux keeps fifteen bytes of a process name, and lsof has no more to print: a program with
/// a longer name would not know itself in the list.
#[cfg(target_os = "linux")]
fn shown_as(mut name: String) -> String {
    let mut kept = name.len().min(15);
    while !name.is_char_boundary(kept) {
        kept -= 1;
    }
    name.truncate(kept);
    name
}
#[cfg(all(unix, not(target_os = "linux")))]
fn shown_as(name: String) -> String {
    name
}

#[cfg(unix)]
fn listing() -> io::Result<Vec<u8>> {
    let uid = unsafe { libc::getuid() }.to_string();
    // `+c 0`: whole process names, so the engine is told apart from a program that starts the
    // same way.
    let args = ["-nP", "+c", "0", "-a", "-u", &uid, "-F0pcRn"];
    command("lsof", &args, None, 12, 16 * 1024 * 1024)?.output()
}

/// Who keeps an object busy: this user's processes with a file open, a file mapped or their
/// working directory at or under `root`, apart from the engine and its tools.
#[cfg(unix)]
pub fn holders(root: &Path) -> io::Result<Vec<(u32, String)>> {
    let held = held(&listing()?, root, &engine(), &kin);
    Ok(held.into_iter().filter(|(pid, _)| alive(*pid)).collect())
}

/// The process is still there. One that ended while lsof was listing holds nothing: a short
/// `git` of another call of the engine, whose launcher is already gone and can no longer be
/// asked whose it was, would otherwise pass for a stranger at work in the object.
#[cfg(unix)]
pub(crate) fn alive(pid: u32) -> bool {
    // Signal 0 only asks whether the process exists; EPERM means it does, as somebody else's.
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    pid > 0
        && (unsafe { libc::kill(pid, 0) } == 0
            || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}
#[cfg(not(unix))]
pub(crate) fn alive(_: u32) -> bool {
    true
}

#[cfg(unix)]
fn held(
    listing: &[u8],
    root: &Path,
    engine: &str,
    kin: &dyn Fn(u32) -> Option<(u32, String)>,
) -> Vec<(u32, String)> {
    users(listing, engine, kin)
        .into_iter()
        .filter(|(_, process)| process.paths.iter().any(|path| path.starts_with(root)))
        .map(|(pid, process)| (pid, process.command))
        .collect()
}

#[cfg(not(unix))]
pub fn holders(_: &Path) -> io::Result<Vec<(u32, String)>> {
    Err(io::Error::other("проверка открытых файлов недоступна"))
}

/// What this user's processes hold, each path with the name of its process.
#[derive(Clone)]
pub struct Activity(Vec<(PathBuf, String)>);
impl Activity {
    #[cfg(test)]
    pub(crate) fn fixed(paths: &[&Path]) -> Self {
        Self(
            paths
                .iter()
                .map(|p| (p.to_path_buf(), "test".into()))
                .collect(),
        )
    }
    pub fn observe() -> io::Result<Self> {
        #[cfg(unix)]
        {
            // A user's cwd and mapped/open files are local evidence of use.
            let users = users(&listing()?, &engine(), &kin);
            let paths: Vec<_> = users
                .into_iter()
                .filter(|(pid, _)| alive(*pid))
                .flat_map(|(_, p)| {
                    p.paths
                        .into_iter()
                        .map(move |path| (path, p.command.clone()))
                })
                .collect();
            if paths.is_empty() {
                return Err(io::Error::other("список открытых файлов недоступен"));
            }
            Ok(Self(paths))
        }
        #[cfg(not(unix))]
        {
            Err(io::Error::other("проверка открытых файлов недоступна"))
        }
    }
    pub fn uses(&self, root: &Path) -> bool {
        self.user(root).is_some()
    }
    /// The name of a process that holds something at or under `root`.
    pub fn user(&self, root: &Path) -> Option<&str> {
        self.0
            .iter()
            .find(|(path, _)| path.starts_with(root))
            .map(|(_, name)| name.as_str())
    }
    /// The refusal the owner reads, with the process to close.
    pub fn busy(&self, root: &Path) -> Option<String> {
        self.user(root).map(|name| {
            format!("Объект использует работающий процесс «{name}». Закройте его и повторите.")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::unescape;

    #[cfg(unix)]
    #[test]
    fn holders_are_the_processes_with_something_open_under_the_folder() {
        // 500 is another call of the engine, measuring the project; 501 is the `git` it
        // started there. 600 is the agent, started by the engine's console, and 610 the dev
        // server the agent started: that one is a use. 701 is the real `git` that the
        // protected `/usr/bin/git` launcher 700 runs for the engine; lsof does not list 700.
        // 801 runs under a parent lsof does not list either, started by somebody else.
        let listing = b"p410\0R1\0cnode\0\nfcwd\0n/w/app\0\nf12\0n/w/app/node_modules/x.node\0\n\
            p77\0R1\0cPreview\0\nf5\0n/w/application/a.pdf\0\nf6\0n/elsewhere\0\n\
            p90\0R410\0cnext-server\0\nftxt\0n/w/app/.next/server.js\0\n\
            p500\0R300\0cqtclean-engine\0\nf9\0n/w/app/target\0\n\
            p501\0R500\0cgit\0\nfcwd\0n/w/app/.runtime/backups\0\n\
            p600\0R500\0cclaude\0\nfcwd\0n/tmp/desk\0\n\
            p610\0R600\0cnpm\0\nfcwd\0n/w/app/web\0\n\
            p701\0R700\0cgit\0\nfcwd\0n/w/app/.runtime/backups\0\n\
            p801\0R800\0cgit\0\nfcwd\0n/w/app/src\0\n";
        let kin = |pid: u32| match pid {
            700 => Some((500, "git".to_owned())),
            800 => Some((1, "git".to_owned())),
            _ => None,
        };
        let app = std::path::Path::new("/w/app");
        assert_eq!(
            super::held(listing, app, "qtclean-engine", &kin),
            [
                (90, "next-server".to_owned()),
                (410, "node".to_owned()),
                (610, "npm".to_owned()),
                (801, "git".to_owned())
            ]
        );
        let other = std::path::Path::new("/w/other");
        assert!(super::held(listing, other, "qtclean-engine", &kin).is_empty());
        // Under another name the engine and its `git` are anybody's processes again.
        assert_eq!(super::held(listing, app, "qtclean", &kin).len(), 7);
    }

    /// The kernel names the parent of this very process, as it names a launcher lsof skips.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_kernel_names_a_parent() {
        let (parent, name) = super::kin(std::process::id()).unwrap();
        assert_eq!(parent, std::os::unix::process::parent_id());
        assert!(!name.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_tool_is_stopped_at_the_deadline_and_at_the_output_limit() {
        use super::{command, each};
        let began = std::time::Instant::now();
        let late = command("sleep", &["30"], None, 1, 1024).err().unwrap();
        assert_eq!(late.kind(), std::io::ErrorKind::TimedOut);
        assert!(began.elapsed() < std::time::Duration::from_secs(10));
        let loud = command("yes", &[], None, 10, 1024).err().unwrap();
        assert!(loud.to_string().contains("лимит"));
        // Several tools at once keep their own replies and the order of the requests.
        let replies = each(&["a", "b", "c", "d"], |word| {
            command("printf", &[word], None, 10, 1024).and_then(|reply| reply.output())
        });
        let words: Vec<_> = replies.into_iter().map(Result::unwrap).collect();
        assert_eq!(words, [b"a", b"b", b"c", b"d"]);
    }

    #[test]
    fn lsof_names_with_non_latin_letters_are_decoded() {
        let printed = br"/Users/a/Work/\xd0\xbf\xd1\x80/back\\slash/x41";
        assert_eq!(
            unescape(printed),
            "/Users/a/Work/пр/back\\slash/x41".as_bytes()
        );
        assert_eq!(unescape(br"/tail\x4"), br"/tail\x4");
    }
}
