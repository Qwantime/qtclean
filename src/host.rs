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

/// Processes of `lsof -F0pcn` output that hold a file or their working directory at or
/// under `root`: pid and command name, by pid.
#[cfg(unix)]
fn held(listing: &[u8], root: &Path) -> Vec<(u32, String)> {
    use std::os::unix::ffi::OsStrExt;
    let mut found = std::collections::BTreeMap::new();
    let mut process = None;
    for field in listing.split(|b| *b == 0) {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        match field.split_first() {
            Some((b'p', pid)) => {
                process = std::str::from_utf8(pid)
                    .ok()
                    .and_then(|pid| pid.parse::<u32>().ok())
                    .map(|pid| (pid, String::new()));
            }
            Some((b'c', name)) => {
                if let Some(process) = &mut process {
                    process.1 = String::from_utf8_lossy(&unescape(name)).into_owned();
                }
            }
            Some((b'n', name)) => {
                let path = unescape(name);
                if Path::new(std::ffi::OsStr::from_bytes(&path)).starts_with(root)
                    && let Some((pid, command)) = &process
                {
                    found.insert(*pid, command.clone());
                }
            }
            _ => {}
        }
    }
    found.into_iter().collect()
}

/// Who keeps an object busy: this user's processes with a file open, a file mapped or their
/// working directory at or under `root`.
#[cfg(unix)]
pub fn holders(root: &Path) -> io::Result<Vec<(u32, String)>> {
    let uid = unsafe { libc::getuid() }.to_string();
    let listing = command(
        "lsof",
        &["-nP", "-a", "-u", &uid, "-F0pcn"],
        None,
        12,
        16 * 1024 * 1024,
    )?
    .output()?;
    Ok(held(&listing, root))
}

#[cfg(not(unix))]
pub fn holders(_: &Path) -> io::Result<Vec<(u32, String)>> {
    Err(io::Error::other("проверка открытых файлов недоступна"))
}

pub struct Activity(Vec<PathBuf>);
impl Activity {
    #[cfg(test)]
    pub(crate) fn fixed(paths: &[&Path]) -> Self {
        Self(paths.iter().map(|p| p.to_path_buf()).collect())
    }
    pub fn observe() -> io::Result<Self> {
        #[cfg(unix)]
        {
            // A user's cwd and mapped/open files are local evidence of use.
            let uid = unsafe { libc::getuid() }.to_string();
            let out = command(
                "lsof",
                &["-nP", "-a", "-u", &uid, "-F0n"],
                None,
                12,
                16 * 1024 * 1024,
            )?
            .output()?;
            use std::os::unix::ffi::OsStrExt;
            let paths: Vec<_> = out
                .split(|b| *b == 0)
                .filter_map(|field| {
                    let field = field.strip_prefix(b"\n").unwrap_or(field);
                    let path = unescape(field.strip_prefix(b"n")?);
                    path.starts_with(b"/")
                        .then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&path)))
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
        self.0.iter().any(|p| p.starts_with(root))
    }
}

#[cfg(test)]
mod tests {
    use super::unescape;

    #[cfg(unix)]
    #[test]
    fn holders_are_the_processes_with_something_open_under_the_folder() {
        let listing = b"p410\0cnode\0\nfcwd\0n/w/app\0\nf12\0n/w/app/node_modules/x.node\0\n\
            p77\0cPreview\0\nf5\0n/w/application/a.pdf\0\nf6\0n/elsewhere\0\n\
            p90\0cnext-server\0\nftxt\0n/w/app/.next/server.js\0\n";
        assert_eq!(
            super::held(listing, std::path::Path::new("/w/app")),
            [(90, "next-server".to_owned()), (410, "node".to_owned())]
        );
        assert!(super::held(listing, std::path::Path::new("/w/other")).is_empty());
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
