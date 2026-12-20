//! One run of QtArchitect. Its progress lines are passed on as they come and its answer is
//! kept. A stop the owner asks for, or the run's limit, reaches its process group as SIGTERM;
//! if it has not ended after a grace, or the owner asks to stop again, the group is killed.

use crate::projects::vault::process::Between;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// A record that takes longer than this is stopped: QtArchitect's own limit is eight minutes.
pub(super) const LIMIT: Duration = Duration::from_secs(15 * 60);
/// How long QtArchitect gets to end its agent and tidy up after it was asked to stop.
pub(super) const GRACE: Duration = Duration::from_secs(10);
/// How often the run looks whether the program ended or a stop was asked for.
const TICK: Duration = Duration::from_millis(50);
/// The answer is QtArchitect's last line: this much of the end of stdout is kept.
const ANSWER: usize = 4 * 1024 * 1024;
/// A progress line is cut at this length.
const LINE: usize = 64 * 1024;
/// Lines waiting to be read or passed on, at most.
const QUEUE: usize = 256;
/// After the program ended, what is still in the pipes is read this long. A helper that
/// outlived it and holds the pipes open is not waited for.
const LINGER: Duration = Duration::from_secs(2);

/// What brought the run to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Finished,
    /// The owner asked to stop.
    Stopped,
    /// The run lasted longer than its limit.
    Overtime,
}
/// How the run ended.
pub(super) struct Ended {
    pub code: Option<i32>,
    /// What the program printed to stdout.
    pub answer: Vec<u8>,
    /// The last line of stderr that was not a progress line, such as a crash's reason.
    pub last: Option<String>,
    pub end: End,
    /// The program did not end within the grace, or was asked twice, and its group was killed.
    pub killed: bool,
}
/// How long a run may last, and how long it gets to end once asked to.
pub(super) struct Limits {
    pub all: Duration,
    pub grace: Duration,
}

/// Requests to stop that reached the engine while a record ran.
static ASKED: AtomicUsize = AtomicUsize::new(0);
/// While it lives, every request to stop the engine is counted instead of ending it. A stop
/// that an archive listing caught on its own is counted too.
pub(super) struct Stops {
    #[cfg(unix)]
    previous: [(libc::c_int, libc::sighandler_t); 3],
    between: Between,
}
impl Stops {
    pub(super) fn start() -> Self {
        let between = Between::start();
        ASKED.store(0, Ordering::Relaxed);
        #[cfg(unix)]
        {
            extern "C" fn count(_: libc::c_int) {
                ASKED.fetch_add(1, Ordering::Relaxed);
            }
            let handler = count as extern "C" fn(libc::c_int) as libc::sighandler_t;
            // SAFETY: the handler only adds to an integer, which is safe inside a signal.
            let previous = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP].map(|signal| unsafe {
                let before = libc::signal(signal, handler);
                // A signal this process was started to ignore, as under `nohup`, stays ignored.
                if before == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
                (signal, before)
            });
            Self { previous, between }
        }
        #[cfg(not(unix))]
        Self { between }
    }
    /// How many times the owner asked to stop so far.
    pub(super) fn asked(&self) -> usize {
        ASKED.load(Ordering::Relaxed) + usize::from(self.between.asked())
    }
}
impl Drop for Stops {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: restores the dispositions that were in place.
        unsafe {
            for (signal, handler) in self.previous {
                libc::signal(signal, handler);
            }
        }
    }
}

/// The running program. However the run is left, a program still running is asked to end,
/// given the grace, and killed.
struct Running {
    child: Child,
    ended: bool,
}
impl Running {
    /// Signals the private group of this run.
    fn signal(&mut self, kill: bool) {
        #[cfg(unix)]
        // SAFETY: only the group created for this run is signalled.
        unsafe {
            let signal = if kill { libc::SIGKILL } else { libc::SIGTERM };
            libc::kill(-(self.child.id() as i32), signal);
        }
        #[cfg(not(unix))]
        if kill {
            let _ = self.child.kill();
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        self.signal(false);
        let asked = Instant::now();
        while !matches!(self.child.try_wait(), Ok(Some(_))) && asked.elapsed() < GRACE {
            thread::sleep(TICK);
        }
        self.signal(true);
        let _ = self.child.wait();
    }
}

/// One line of at most `most` bytes; the rest of a longer line is passed over.
fn line(reader: &mut impl BufRead, most: usize) -> io::Result<Option<Vec<u8>>> {
    let (mut line, mut any) = (Vec::new(), false);
    loop {
        let available = match reader.fill_buf() {
            Ok(available) => available,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(any.then_some(line));
        }
        any = true;
        let end = available.iter().position(|b| *b == b'\n');
        let taken = end.map_or(available.len(), |at| at + 1);
        let room = most.saturating_sub(line.len());
        line.extend_from_slice(&available[..taken.min(room)]);
        reader.consume(taken);
        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

/// Runs the command to its end. `stops` tells how many times the owner asked to stop; each
/// line of the program's stderr goes to `progress` as it comes, on a writer of its own, so a
/// reader of the progress that stopped reading holds nothing up: its lines are dropped.
pub(super) fn run(
    mut command: Command,
    stops: &dyn Fn() -> usize,
    limits: Limits,
    progress: Box<dyn Write + Send>,
) -> io::Result<Ended> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut running = Running {
        child: command.spawn()?,
        ended: false,
    };
    // The command holds its ends of the pipes until it is dropped.
    drop(command);
    let (lines, heard) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
    if let Some(pipe) = running.child.stderr.take() {
        thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            while let Ok(Some(text)) = line(&mut reader, LINE) {
                if lines.send(text).is_err() {
                    break;
                }
            }
        });
    }
    // The answer as far as it was read, and whether the pipe was read to its end.
    let answer = Arc::new(Mutex::new(Vec::new()));
    let (closed, read) = mpsc::channel::<()>();
    if let Some(mut pipe) = running.child.stdout.take() {
        let answer = Arc::clone(&answer);
        thread::spawn(move || {
            let mut piece = [0u8; 8192];
            while let Ok(count @ 1..) = pipe.read(&mut piece) {
                let Ok(mut kept) = answer.lock() else { break };
                kept.extend_from_slice(&piece[..count]);
                // A talkative run does not push its answer out: the end is what is kept.
                if kept.len() > 2 * ANSWER {
                    let over = kept.len() - ANSWER;
                    kept.drain(..over);
                }
            }
            let _ = closed.send(());
        });
    }
    let (pass, passing) = mpsc::sync_channel::<String>(QUEUE);
    let (done, written) = mpsc::channel::<()>();
    thread::spawn(move || {
        let mut progress = progress;
        for text in passing {
            let _ = writeln!(progress, "{text}").and_then(|()| progress.flush());
        }
        let _ = done.send(());
    });
    let mut last = None;
    let mut hear = |text: Vec<u8>| {
        let text = String::from_utf8_lossy(&text);
        let text = text.trim_end_matches(['\n', '\r']).to_owned();
        if !text.is_empty() && serde_json::from_str::<serde_json::Value>(&text).is_err() {
            last = Some(text.clone());
        }
        let _ = pass.try_send(text);
    };
    // When the group was asked to end, and how many stops had been asked for then.
    let mut asked: Option<(Instant, usize)> = None;
    let (mut end, mut killed) = (End::Finished, false);
    let code = loop {
        if let Some(status) = running.child.try_wait()? {
            running.ended = true;
            break status.code();
        }
        let count = stops();
        match asked {
            None if count > 0 || started.elapsed() >= limits.all => {
                end = if count > 0 {
                    End::Stopped
                } else {
                    End::Overtime
                };
                running.signal(false);
                asked = Some((Instant::now(), count));
            }
            Some((at, then)) if at.elapsed() >= limits.grace || count > then => {
                running.signal(true);
                killed = true;
                let status = running.child.wait()?;
                running.ended = true;
                break status.code();
            }
            _ => {}
        }
        match heard.recv_timeout(TICK) {
            Ok(text) => hear(text),
            // The program closed its stderr and goes on.
            Err(RecvTimeoutError::Disconnected) => thread::sleep(TICK),
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    let until = Instant::now() + LINGER;
    let left = || until.saturating_duration_since(Instant::now());
    while let Ok(text) = heard.recv_timeout(left()) {
        hear(text);
    }
    // What a helper that still holds the pipe has not let end is handed over as it is.
    let _ = read.recv_timeout(left());
    let mut answer = answer.lock().map(|kept| kept.clone()).unwrap_or_default();
    let over = answer.len().saturating_sub(ANSWER);
    answer.drain(..over);
    drop(hear);
    drop(pass);
    let _ = written.recv_timeout(left());
    Ok(Ended {
        code,
        answer,
        last,
        end,
        killed,
    })
}

#[cfg(all(test, unix))]
mod tests;
