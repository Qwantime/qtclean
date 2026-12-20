//! The PTY opens locally. Only the first submitted question starts an agent conversation.
mod claude;
mod codex;
mod journal;
use super::{field, invalid, plain, printable};
use journal::Journal;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The folders of the agents' programs the console would start, for a program that starts
/// them by name, as QtArchitect does.
pub fn folders() -> Vec<PathBuf> {
    let found = [claude::executable().ok(), codex::executable().ok()];
    let folders = found.into_iter().flatten();
    folders
        .filter_map(|path| path.parent().map(Path::to_path_buf))
        .collect()
}

/// The owner's agent CLI that answers in the project terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
}

impl std::str::FromStr for Agent {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            _ => Err("ожидается claude или codex"),
        }
    }
}

/// What every provider needs to open the project for its agent.
struct Launch {
    cwd: PathBuf,
    engine: String,
    /// Arguments that make the engine serve this project's tools over stdio.
    mcp: Vec<String>,
    guide: PathBuf,
    report_dir: PathBuf,
    info: Value,
    /// The project root the agent may read and work in.
    project: String,
}

impl Launch {
    fn prepare(desk: &Path, guide: &Path, report_dir: &Path, info: &Value) -> io::Result<Self> {
        let text = |path: &Path, problem| path.to_str().map(str::to_owned).ok_or(invalid(problem));
        let mcp = [
            "mcp",
            "--report-dir",
            &text(report_dir, "Недоступный путь отчёта")?,
            "--project",
            field(info, "project"),
            "--desk",
            &text(desk, "Недоступный путь выбора")?,
            "--guide",
            &text(guide, "Недоступный путь справочника агента")?,
        ];
        Ok(Self {
            cwd: desk
                .parent()
                .ok_or_else(|| invalid("Нет папки терминала"))?
                .into(),
            project: field(&info["brief"], "root").to_owned(),
            engine: text(&std::env::current_exe()?, "Недоступный путь ядра")?,
            mcp: mcp.map(String::from).into(),
            guide: guide.into(),
            report_dir: report_dir.into(),
            info: info.clone(),
        })
    }

    /// The agent's standing instructions. They are the same for every project and every
    /// dialog, so the provider's prompt cache serves them to the next dialog too.
    fn guide(&self) -> io::Result<String> {
        fs::read_to_string(&self.guide)
    }

    /// What the agent knows about the project before its first tool call. It changes with
    /// every scan, so it opens the dialog instead of sitting in the cached instructions.
    /// Built when a conversation starts: reading the report and asking Git costs time that
    /// a follow-up question does not need.
    fn brief(&self) -> String {
        let selected = self.info["selectedCount"].as_u64().unwrap_or(0);
        let selection = match selected {
            0 => "Owner's selection in the app: nothing selected.".to_owned(),
            n => format!("Owner's selection in the app: {n} objects. Read them with selection."),
        };
        format!("{}\n{selection}", summary(&self.report_dir, &self.info))
    }
}

/// What the agent knows about the project before its first tool call: the engine's brief
/// from the report on disk, or the app's short summary when there is no report to read.
fn summary(report_dir: &Path, info: &Value) -> String {
    crate::disk::small_file(&report_dir.join("last.json"), 48 * 1024 * 1024)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .and_then(|report| {
            super::project::brief::render(&report, field(info, "project"), crate::model::now())
        })
        .map(|brief| format!("# Project brief from QtClean\n\n{brief}"))
        .unwrap_or_else(|| format!("# Project summary from QtClean (JSON)\n\n{}", info["brief"]))
}

trait Provider {
    /// Answers one question in the terminal and tells whether the agent finished its answer.
    /// An error says what the owner can fix.
    fn answer(
        &mut self,
        launch: &Launch,
        question: &str,
        journal: &mut Journal,
    ) -> io::Result<bool>;
}

fn clean_text(s: &str) -> String {
    plain(s, 130)
}

// A host daemon normally survives its client. These hosts belong to one QtClean instance.
// The check is limited to the private foreground group established by Qtbar's PTY host.
#[cfg(unix)]
fn follow_app(pid: i32) {
    if pid <= 1 || unsafe { libc::getpid() != libc::getpgrp() } {
        return;
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            if unsafe { libc::kill(pid, 0) } == -1
                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            {
                unsafe {
                    libc::kill(0, libc::SIGHUP);
                }
                return;
            }
        }
    });
}

#[cfg(target_os = "macos")]
fn question() -> io::Result<Option<String>> {
    use std::ffi::{CStr, c_char};
    #[link(name = "edit")]
    unsafe extern "C" {
        fn readline(prompt: *const c_char) -> *mut c_char;
    }
    // libedit owns the input buffer until readline returns it to its caller.
    let raw = unsafe { readline(c"› ".as_ptr()) };
    if raw.is_null() {
        return Ok(None);
    }
    let line = unsafe { CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned();
    unsafe { libc::free(raw.cast()) };
    Ok(Some(line))
}

#[cfg(not(target_os = "macos"))]
fn question() -> io::Result<Option<String>> {
    use std::io::{BufRead, Write};
    print!("› ");
    io::stdout().flush()?;
    let mut line = String::new();
    Ok((io::stdin().lock().read_line(&mut line)? > 0).then_some(line))
}

fn desk_info(desk: &Path) -> io::Result<Value> {
    Ok(serde_json::from_slice(&crate::disk::small_file(
        desk,
        1024 * 1024,
    )?)?)
}

fn provider(
    agent: Agent,
    model: Option<String>,
    effort: Option<String>,
) -> (Box<dyn Provider>, &'static str) {
    match agent {
        Agent::Claude => (Box::new(claude::Claude::new(model, effort)), "claude"),
        Agent::Codex => (Box::new(codex::Codex::new(model, effort)), "codex"),
    }
}

/// One question without a terminal, for scripts, measurements and tests. The answer goes
/// to stdout as it arrives; the dialog and its usage are journaled as in the terminal.
/// Requests for the owner still wait for an answer next to the desk.
pub fn ask(
    desk: &Path,
    guide: &Path,
    report_dir: &Path,
    agent: Agent,
    tuning: (Option<String>, Option<String>),
    question: &str,
) -> io::Result<bool> {
    let info = desk_info(desk)?;
    if agent == Agent::Claude {
        claude::follow();
    }
    let (mut provider, name) = provider(agent, tuning.0, tuning.1);
    let mut journal = Journal::new(report_dir, &info, name);
    journal.question(question);
    let launch = Launch::prepare(desk, guide, report_dir, &info)?;
    provider.answer(&launch, question, &mut journal)
}

pub fn run(
    desk: &Path,
    guide: &Path,
    report_dir: &Path,
    parent: i32,
    agent: Agent,
    model: Option<String>,
    effort: Option<String>,
) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    unsafe {
        libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
    }
    #[cfg(unix)]
    follow_app(parent);
    // Before the first line appears: the owner may press Ctrl-C the moment the prompt shows.
    if agent == Agent::Claude {
        claude::guard();
    }
    let info = desk_info(desk)?;
    let brief = &info["brief"];
    println!(
        "\x1b[1;38;2;148;210;231m{}\x1b[0m    Связи · {}    Сессии · {}",
        clean_text(field(brief, "name")),
        brief["links"],
        brief["sessions"]
    );
    if let Some(top) = brief["largest"].as_array().and_then(|l| l.first()) {
        println!(
            "{}  ·  {}",
            clean_text(field(top, "title")),
            clean_text(field(top, "size"))
        );
    }
    println!("\x1b[38;2;163;182;199mВведите вопрос о проекте и нажмите Return.\x1b[0m");
    let (mut provider, name) = provider(agent, model, effort);
    let mut journal = Journal::new(report_dir, &info, name);
    while let Some(line) = question()? {
        let q = line.trim();
        if q.is_empty() {
            continue;
        }
        let info = desk_info(desk)?;
        fs::write(desk.with_extension("started"), b"1")?;
        journal.question(q);
        let result = Launch::prepare(desk, guide, report_dir, &info)
            .and_then(|launch| provider.answer(&launch, q, &mut journal));
        if let Err(error) = result {
            let note = format!("{} Попробуйте ещё раз.", clean_text(&error.to_string()));
            journal.ended(&note);
            println!("{note}");
        }
    }
    Ok(())
}
