//! The PTY opens locally. Only the first submitted question starts an agent conversation.
mod claude;
mod codex;
mod journal;
use super::{field, invalid};
use journal::Journal;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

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
    instructions: String,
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
        ];
        Ok(Self {
            cwd: desk
                .parent()
                .ok_or_else(|| invalid("Нет папки терминала"))?
                .into(),
            project: field(&info["brief"], "root").to_owned(),
            engine: text(&std::env::current_exe()?, "Недоступный путь ядра")?,
            mcp: mcp.map(String::from).into(),
            instructions: format!(
                "{}\nСводка открытого проекта из QtClean (JSON)\n{}",
                fs::read_to_string(guide)?,
                info["brief"]
            ),
        })
    }
}

trait Provider {
    /// Answers one question in the terminal. An error says what the owner can fix.
    fn answer(&mut self, launch: &Launch, question: &str, journal: &mut Journal) -> io::Result<()>;
}

fn printable(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn clean_text(s: &str) -> String {
    s.chars().filter(|c| printable(*c)).take(130).collect()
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
    let read = || -> io::Result<Value> {
        Ok(serde_json::from_slice(&crate::disk::small_file(
            desk,
            1024 * 1024,
        )?)?)
    };
    let info = read()?;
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
    let (mut provider, name): (Box<dyn Provider>, _) = match agent {
        Agent::Claude => {
            claude::guard();
            (Box::new(claude::Claude::new(model, effort)), "claude")
        }
        Agent::Codex => (Box::new(codex::Codex::new(model, effort)), "codex"),
    };
    let mut journal = Journal::new(report_dir, &info, name);
    while let Some(line) = question()? {
        let q = line.trim();
        if q.is_empty() {
            continue;
        }
        let info = read()?;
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
