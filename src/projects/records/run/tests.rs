//! A run of a shell script in QtArchitect's place: progress passed on, the answer kept, a stop
//! and the limit passed on as SIGTERM, and a program that does not end killed after the grace.
use super::*;
use std::sync::atomic::AtomicUsize;

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
}
/// What the run passed on, readable after it.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<u8>>>);
impl Write for Seen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Seen {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}
const ORDINARY: Limits = Limits {
    all: LIMIT,
    grace: GRACE,
};
fn quiet() -> Box<dyn Write + Send> {
    Box::new(io::sink())
}

#[test]
fn progress_is_passed_on_line_by_line_cut_at_its_bound_and_the_answer_is_kept() {
    let script = r#"echo '{"t":0.1,"event":"start","text":"harbor"}' >&2
        echo 'thread main panicked' >&2
        head -c 100000 /dev/zero | tr '\0' 'x' >&2; echo >&2
        echo '{"t":0.2,"event":"written","text":"ok"}' >&2
        echo '{"out":"/x.md"}'; exit 0"#;
    let seen = Seen::default();
    let ended = run(shell(script), &|| 0, ORDINARY, Box::new(seen.clone())).unwrap();
    assert_eq!(
        (ended.code, ended.end, ended.killed),
        (Some(0), End::Finished, false)
    );
    assert_eq!(
        String::from_utf8(ended.answer).unwrap(),
        "{\"out\":\"/x.md\"}\n"
    );
    let progress = seen.text();
    let lines: Vec<&str> = progress.lines().collect();
    assert_eq!(lines.len(), 4, "{}", progress.len());
    assert!(lines[0].contains("start") && lines[3].contains("written"));
    assert_eq!(lines[2].len(), LINE);
    assert_eq!(ended.last.map(|last| last.len()), Some(LINE));
}

#[test]
fn a_program_that_closes_its_stderr_is_still_waited_for() {
    let script = "exec 2>&-; sleep 0.3; echo '{\"out\":\"/x.md\"}'";
    let ended = run(shell(script), &|| 0, ORDINARY, quiet()).unwrap();
    assert_eq!(ended.code, Some(0));
    assert!(String::from_utf8(ended.answer).unwrap().contains("/x.md"));
}

/// A helper that outlives the program and keeps its stdout open costs neither the answer nor
/// more than a moment.
#[test]
fn the_answer_is_handed_over_once_the_program_itself_has_ended() {
    let script = "(trap '' TERM; sleep 4) & echo '{\"out\":\"/x.md\"}'; exit 0";
    let started = Instant::now();
    let ended = run(shell(script), &|| 0, ORDINARY, quiet()).unwrap();
    assert!(String::from_utf8(ended.answer).unwrap().contains("/x.md"));
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_stop_reaches_the_group_as_sigterm_and_the_run_waits_for_the_program_to_tidy_up() {
    let temp = tempfile::tempdir().unwrap();
    let mark = temp.path().join("term");
    let script = format!(
        "trap 'sleep 0.3; echo stopped > {mark}; echo \"{{\\\"error\\\":{{\\\"kind\\\":\\\"cancelled\\\"}}}}\"; exit 1' TERM
        echo '{{\"event\":\"agent\"}}' >&2
        sleep 30 & wait $!",
        mark = mark.display()
    );
    let asked = AtomicUsize::new(0);
    let started = Instant::now();
    let ended = thread::scope(|scope| {
        let stops = || asked.load(Ordering::Relaxed);
        let run = scope.spawn(move || run(shell(&script), &stops, ORDINARY, quiet()));
        thread::sleep(Duration::from_millis(300));
        asked.store(1, Ordering::Relaxed);
        run.join().unwrap().unwrap()
    });
    assert_eq!(
        (ended.end, ended.killed, ended.code),
        (End::Stopped, false, Some(1))
    );
    assert!(
        String::from_utf8(ended.answer)
            .unwrap()
            .contains("cancelled")
    );
    assert_eq!(std::fs::read_to_string(&mark).unwrap(), "stopped\n");
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// A program that ignores SIGTERM is killed after the grace, with its helpers: at the limit,
/// or at once when the owner asks again.
#[test]
fn a_program_that_ignores_sigterm_is_killed_after_the_grace_or_a_second_stop() {
    let script = "trap '' TERM; echo '{\"event\":\"agent\"}' >&2; sleep 30 & wait $!";
    let short = Limits {
        all: Duration::from_millis(300),
        grace: Duration::from_millis(300),
    };
    let started = Instant::now();
    let ended = run(shell(script), &|| 0, short, quiet()).unwrap();
    assert_eq!(
        (ended.end, ended.killed, ended.code),
        (End::Overtime, true, None)
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    let asked = AtomicUsize::new(0);
    let started = Instant::now();
    let ended = thread::scope(|scope| {
        let stops = || asked.load(Ordering::Relaxed);
        let run = scope.spawn(move || run(shell(script), &stops, ORDINARY, quiet()));
        thread::sleep(Duration::from_millis(300));
        asked.store(1, Ordering::Relaxed);
        thread::sleep(Duration::from_millis(300));
        asked.store(2, Ordering::Relaxed);
        run.join().unwrap().unwrap()
    });
    assert_eq!((ended.end, ended.killed), (End::Stopped, true));
    assert!(started.elapsed() < GRACE, "{:?}", started.elapsed());
}

#[test]
fn a_flood_of_progress_that_nobody_reads_holds_up_neither_the_run_nor_a_stop() {
    /// A reader of the progress that stopped reading.
    struct Stuck;
    impl Write for Stuck {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            thread::sleep(Duration::from_secs(3600));
            Ok(0)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let script = "trap 'exit 1' TERM; while :; do echo '{\"event\":\"tool\"}' >&2; done";
    let asked = AtomicUsize::new(0);
    let started = Instant::now();
    let ended = thread::scope(|scope| {
        let stops = || asked.load(Ordering::Relaxed);
        let run = scope.spawn(move || run(shell(script), &stops, ORDINARY, Box::new(Stuck)));
        thread::sleep(Duration::from_millis(500));
        asked.store(1, Ordering::Relaxed);
        run.join().unwrap().unwrap()
    });
    assert_eq!(ended.end, End::Stopped);
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_talkative_run_keeps_its_answer_at_the_end_of_stdout() {
    let script = "head -c 6000000 /dev/zero | tr '\\0' 'x'; echo; echo '{\"out\":\"/x.md\"}'";
    let ended = run(shell(script), &|| 0, ORDINARY, quiet()).unwrap();
    assert!(ended.answer.len() <= ANSWER, "{}", ended.answer.len());
    assert!(ended.answer.ends_with(b"{\"out\":\"/x.md\"}\n"));
}
