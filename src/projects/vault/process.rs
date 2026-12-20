//! Runs restic, Docker and the keychain tool with a scrubbed environment. Unlike the bounded
//! evidence commands in `host`, a run here may last for hours, takes input, and keeps what the
//! tool wrote to stderr: that text is the reason shown to the owner.

use std::{
    ffi::{OsStr, OsString},
    io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

/// An app started from Finder has no shell PATH, so the usual install folders are listed.
const FOLDERS: &str = "/usr/bin:/usr/sbin:/bin:/sbin:/opt/homebrew/bin:/usr/local/bin:/Applications/Docker.app/Contents/Resources/bin";
/// The end of stderr is where a tool states why it failed.
const KEPT: usize = 64 * 1024;
/// How long an interrupted tool gets to release its locks before it is killed.
const GRACE: Duration = Duration::from_secs(10);

fn folders() -> OsString {
    if cfg!(target_os = "macos") {
        FOLDERS.into()
    } else {
        std::env::var_os("PATH").unwrap_or_default()
    }
}
fn find(folders: &OsStr, tool: &str) -> Option<PathBuf> {
    std::env::split_paths(folders)
        .map(|folder| folder.join(tool))
        .find(|path| path.is_file())
}
/// The full path of an installed tool.
pub(in crate::projects) fn locate(tool: &str) -> Option<PathBuf> {
    find(&folders(), tool)
}

/// A command that sees only what the tools need: where to find each other, the home folder
/// with the keychain and Docker settings, and the cache and temporary folders.
pub(in crate::projects) fn tool(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", folders())
        .env("LC_ALL", "C");
    if let Some(home) = std::env::home_dir() {
        command.env("HOME", home);
    }
    for key in ["TMPDIR", "RESTIC_CACHE_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A private group: stopping the run also stops helpers the tool started itself.
        command.process_group(0);
    }
    command
}

/// What the tool reads.
pub(in crate::projects) enum Feed<'a> {
    Nothing,
    Text(&'a [u8]),
    Pipe(PipeReader),
}
/// Where the tool's stdout goes.
pub(in crate::projects) enum Sink<'a> {
    Lines(&'a mut (dyn FnMut(&[u8]) + Send)),
    Pipe(PipeWriter),
    Nowhere,
}
pub(in crate::projects) struct Ended {
    pub code: Option<i32>,
    pub errors: String,
}

/// Signal that asked this process to stop while a `Watch` lived, 0 when none did.
static STOP: AtomicI32 = AtomicI32::new(0);
/// How many `Watch`es live: a stop one of them caught holds until the outermost one ends.
static WATCHING: AtomicUsize = AtomicUsize::new(0);
/// A `Between` lives: a stop a `Watch` caught is handed on to the steps after it.
static BETWEEN: AtomicBool = AtomicBool::new(false);

/// `to` takes the signal `from` holds, if it holds one.
fn hand(from: &AtomicI32, to: &AtomicI32) {
    let signal = from.load(Ordering::Relaxed);
    if signal != 0 {
        to.store(signal, Ordering::Relaxed);
    }
}

fn stopped(flag: &AtomicI32) -> Option<io::Error> {
    (flag.load(Ordering::Relaxed) != 0)
        .then(|| io::Error::new(io::ErrorKind::Interrupted, "Операция прервана."))
}

/// While it lives, a request to stop the process ends the running tool and fails the operation
/// with `Interrupted` instead of ending the process at once. The caller then removes what it
/// started, and the owner is told what was left half done. Under a `Between`, a stop asked for
/// before the operation began stops its first tool, and a stop it caught outlives it.
pub(in crate::projects) struct Watch {
    #[cfg(unix)]
    previous: [(libc::c_int, libc::sighandler_t); 3],
}
impl Watch {
    pub(in crate::projects) fn start() -> Self {
        #[cfg(unix)]
        {
            extern "C" fn note(signal: libc::c_int) {
                STOP.store(signal, Ordering::Relaxed);
            }
            let handler = note as extern "C" fn(libc::c_int) as libc::sighandler_t;
            // SAFETY: the handler only stores an integer, which is safe inside a signal.
            let previous = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP].map(|signal| unsafe {
                let before = libc::signal(signal, handler);
                // A signal this process was started to ignore, as under `nohup`, stays ignored.
                if before == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
                (signal, before)
            });
            Self::watching();
            Self { previous }
        }
        #[cfg(not(unix))]
        {
            Self::watching();
            Self {}
        }
    }
    /// One more operation that heeds a stop. One asked for between steps is a stop for it too.
    fn watching() {
        WATCHING.fetch_add(1, Ordering::Relaxed);
        hand(&AFTER, &STOP);
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: restores the dispositions that were in place.
        unsafe {
            for (signal, handler) in self.previous {
                libc::signal(signal, handler);
            }
        }
        // The outermost operation ends: a stop it caught is the run's, so the steps after it
        // see it, and the flag is clear for the next operation.
        if WATCHING.fetch_sub(1, Ordering::Relaxed) == 1 {
            if BETWEEN.load(Ordering::Relaxed) {
                hand(&STOP, &AFTER);
            }
            STOP.store(0, Ordering::Relaxed);
        }
    }
}

/// Signal that asked a run of steps to end after the step in hand, 0 when none did.
static AFTER: AtomicI32 = AtomicI32::new(0);

/// While it lives, a request to stop the process is noted instead of ending it at once, and a
/// run of steps ends between two of them once `asked` says so: the step in hand is finished.
/// An operation that starts a `Watch` of its own, as a snapshot or a cut of the history does,
/// heeds such a request itself while it runs.
pub(in crate::projects) struct Between {
    #[cfg(unix)]
    previous: [(libc::c_int, libc::sighandler_t); 3],
}
impl Between {
    pub(in crate::projects) fn start() -> Self {
        AFTER.store(0, Ordering::Relaxed);
        BETWEEN.store(true, Ordering::Relaxed);
        #[cfg(unix)]
        {
            extern "C" fn note(signal: libc::c_int) {
                AFTER.store(signal, Ordering::Relaxed);
            }
            let handler = note as extern "C" fn(libc::c_int) as libc::sighandler_t;
            // SAFETY: the handler only stores an integer, which is safe inside a signal.
            let previous = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP].map(|signal| unsafe {
                let before = libc::signal(signal, handler);
                if before == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
                (signal, before)
            });
            Self { previous }
        }
        #[cfg(not(unix))]
        Self {}
    }
    /// The owner asked the run to stop since it started.
    pub(in crate::projects) fn asked(&self) -> bool {
        AFTER.load(Ordering::Relaxed) != 0
    }
}
impl Drop for Between {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: restores the dispositions that were in place.
        unsafe {
            for (signal, handler) in self.previous {
                libc::signal(signal, handler);
            }
        }
        BETWEEN.store(false, Ordering::Relaxed);
        AFTER.store(0, Ordering::Relaxed);
    }
}

struct Running(Child);
impl Running {
    /// Signals the whole private group of this run.
    fn signal(&mut self, kill: bool) {
        #[cfg(unix)]
        // SAFETY: only the group created for this invocation is signalled.
        unsafe {
            let signal = if kill { libc::SIGKILL } else { libc::SIGTERM };
            libc::kill(-(self.0.id() as i32), signal);
        }
        #[cfg(not(unix))]
        if kill {
            let _ = self.0.kill();
        }
    }
    /// `heed` is the flag a request to stop raises, for a run that such a request ends.
    fn wait(
        &mut self,
        name: &str,
        limit: Option<Duration>,
        heed: Option<&AtomicI32>,
    ) -> io::Result<Option<i32>> {
        let started = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status.code());
            }
            if let Some(asked_to_stop) = heed.and_then(stopped) {
                self.signal(false);
                let asked = Instant::now();
                while self.0.try_wait()?.is_none() && asked.elapsed() < GRACE {
                    thread::sleep(Duration::from_millis(20));
                }
                return Err(asked_to_stop);
            }
            if let Some(limit) = limit.filter(|limit| started.elapsed() >= *limit) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("{name} не ответил за {} с", limit.as_secs()),
                ));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.signal(true);
        let _ = self.0.wait();
    }
}

fn tail(mut pipe: impl Read) -> String {
    let (mut kept, mut chunk) = (Vec::new(), [0u8; 8192]);
    while let Ok(read @ 1..) = pipe.read(&mut chunk) {
        kept.extend_from_slice(&chunk[..read]);
        if kept.len() > 2 * KEPT {
            kept.drain(..kept.len() - KEPT);
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// Runs the tool to its end. Without a limit the run lasts as long as the tool works. A
/// request to stop the process ends any run early and keeps a new one from starting.
pub(in crate::projects) fn run(
    command: Command,
    feed: Feed,
    sink: Sink,
    limit: Option<Duration>,
) -> io::Result<Ended> {
    heeding(&STOP, command, feed, sink, limit)
}
/// `run` under a given flag. The process has one, raised by a signal; a test brings its own,
/// so that it neither ends nor spares a run of another test.
fn heeding(
    stop: &AtomicI32,
    command: Command,
    feed: Feed,
    sink: Sink,
    limit: Option<Duration>,
) -> io::Result<Ended> {
    match stopped(stop) {
        Some(asked_to_stop) => Err(asked_to_stop),
        None => start(command, feed, sink, limit, Some(stop)),
    }
}
/// Fails with `Interrupted` once a request to stop has arrived, for work the engine does
/// itself between runs of a tool.
pub(in crate::projects) fn halted() -> io::Result<()> {
    stopped(&STOP).map_or(Ok(()), Err)
}
/// Runs a tool that removes what an operation started. It runs after a request to stop too:
/// only the limit ends it.
pub(super) fn tidy(command: Command, limit: Duration) -> io::Result<Ended> {
    start(command, Feed::Nothing, Sink::Nowhere, Some(limit), None)
}
fn start(
    mut command: Command,
    feed: Feed,
    sink: Sink,
    limit: Option<Duration>,
    heed: Option<&AtomicI32>,
) -> io::Result<Ended> {
    let name = Path::new(command.get_program())
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let (stdin, text) = match feed {
        Feed::Nothing => (Stdio::null(), None),
        Feed::Text(text) => (Stdio::piped(), Some(text)),
        Feed::Pipe(pipe) => (pipe.into(), None),
    };
    let (stdout, lines) = match sink {
        Sink::Lines(each) => (Stdio::piped(), Some(each)),
        Sink::Pipe(pipe) => (pipe.into(), None),
        Sink::Nowhere => (Stdio::null(), None),
    };
    command.stdin(stdin).stdout(stdout).stderr(Stdio::piped());
    let mut child = Running(command.spawn().map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => io::Error::other(format!("{name} не найден на компьютере.")),
        _ => e,
    })?);
    // The command holds its ends of the pipes. A reader downstream sees the end of the stream
    // only after they close.
    drop(command);
    let (input, output) = (child.0.stdin.take(), child.0.stdout.take());
    let errors = child
        .0
        .stderr
        .take()
        .map(|pipe| thread::spawn(|| tail(pipe)));
    let code = thread::scope(|scope| {
        if let (Some(mut pipe), Some(text)) = (input, text) {
            scope.spawn(move || pipe.write_all(text));
        }
        if let (Some(pipe), Some(each)) = (output, lines) {
            scope.spawn(move || {
                let (mut reader, mut line) = (BufReader::new(pipe), Vec::new());
                while reader
                    .read_until(b'\n', &mut line)
                    .is_ok_and(|read| read > 0)
                {
                    each(line.strip_suffix(b"\n").unwrap_or(&line));
                    line.clear();
                }
            });
        }
        let code = child.wait(&name, limit, heed);
        // Whatever is left of the group must let go of the pipes before the readers can end.
        child.signal(true);
        code
    })?;
    let errors = errors.and_then(|reader| reader.join().ok());
    Ok(Ended {
        code,
        errors: errors.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_found_only_where_it_is_installed() {
        let folder = tempfile::tempdir().unwrap();
        let empty = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("restic"), "").unwrap();
        let both = std::env::join_paths([empty.path(), folder.path()]).unwrap();
        assert_eq!(find(&both, "restic"), Some(folder.path().join("restic")));
        assert_eq!(find(empty.path().as_os_str(), "restic"), None);
    }

    #[cfg(unix)]
    #[test]
    fn output_arrives_line_by_line_and_stderr_is_kept() {
        let mut command = tool("/bin/sh");
        command.args([
            "-c",
            "read word; echo one; echo $word; echo why >&2; exit 3",
        ]);
        let mut seen = Vec::new();
        let mut each = |line: &[u8]| seen.push(String::from_utf8_lossy(line).into_owned());
        let ended = run(command, Feed::Text(b"two\n"), Sink::Lines(&mut each), None).unwrap();
        assert_eq!(ended.code, Some(3));
        assert_eq!(ended.errors, "why\n");
        assert_eq!(seen, ["one", "two"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_limit_ends_a_tool_and_the_helpers_it_started() {
        let mut command = tool("/bin/sh");
        command.args(["-c", "sleep 30 & sleep 30"]);
        let started = Instant::now();
        let limit = Some(Duration::from_millis(200));
        let error = run(command, Feed::Nothing, Sink::Lines(&mut |_| {}), limit)
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        // The background sleep holds the pipes: the run returns only because the group died.
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// A stop asked for between steps is a stop for the next tool, and one a tool's operation
    /// caught is handed back to the steps. The test's own flags stand for the process's.
    #[cfg(unix)]
    #[test]
    fn a_stop_is_handed_between_the_steps_and_the_tools_both_ways() {
        let (after, stop, back) = (AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0));
        hand(&after, &stop);
        assert_eq!(stop.load(Ordering::Relaxed), 0);
        after.store(libc::SIGTERM, Ordering::Relaxed);
        hand(&after, &stop);
        let mut command = tool("/bin/sh");
        command.args(["-c", "exit 0"]);
        let refused = heeding(&stop, command, Feed::Nothing, Sink::Nowhere, None);
        assert_eq!(refused.err().unwrap().kind(), io::ErrorKind::Interrupted);
        hand(&stop, &back);
        assert_eq!(back.load(Ordering::Relaxed), libc::SIGTERM);
    }

    #[cfg(unix)]
    #[test]
    fn a_request_to_stop_ends_a_run_and_spares_the_cleanup() {
        let shell = |script: &str| {
            let mut command = tool("/bin/sh");
            command.args(["-c", script]);
            command
        };
        // The test's own flag: the process-wide one belongs to every test that runs a tool.
        let stop = AtomicI32::new(0);
        let under =
            |script: &str| heeding(&stop, shell(script), Feed::Nothing, Sink::Nowhere, None);
        let started = Instant::now();
        let ended = thread::scope(|scope| {
            let long = scope.spawn(|| under("sleep 30"));
            thread::sleep(Duration::from_millis(200));
            stop.store(libc::SIGTERM, Ordering::Relaxed);
            long.join().unwrap()
        });
        assert_eq!(ended.err().unwrap().kind(), io::ErrorKind::Interrupted);
        // Nothing new starts, but what removes leftovers still runs.
        assert_eq!(
            under("exit 0").err().unwrap().kind(),
            io::ErrorKind::Interrupted
        );
        let tidied = tidy(shell("exit 7"), Duration::from_secs(5)).unwrap();
        assert_eq!(tidied.code, Some(7));
        assert!(started.elapsed() < GRACE);
    }
}
