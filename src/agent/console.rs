//! The PTY opens locally. Only the first submitted question starts a Codex conversation.
use super::{field, invalid};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const MODEL: &str = "gpt-6.2-sol";
const EFFORT: &str = "medium";

fn codex_path() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| invalid("Нет домашней папки"))?;
    [
        PathBuf::from("/opt/homebrew/bin/codex"),
        "/usr/local/bin/codex".into(),
        PathBuf::from(home).join(".local/bin/codex"),
        "/Applications/Codex.app/Contents/Resources/codex".into(),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| invalid("Для диалога установите Codex CLI и войдите через ChatGPT."))
}

fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(130)
        .collect()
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

fn override_value(cmd: &mut Command, key: &str, value: impl AsRef<str>) {
    cmd.arg("-c").arg(format!("{key}={}", value.as_ref()));
}

fn codex_command(
    desk: &Path,
    guide: &Path,
    report_dir: &Path,
    info: &Value,
) -> io::Result<Command> {
    let executable = codex_path()?;
    let cwd = desk
        .parent()
        .ok_or_else(|| invalid("Нет папки терминала"))?;
    // Keep the existing subscription login. Disable inherited MCP servers individually:
    // Codex merges maps, including an empty mcp_servers override.
    let list = Command::new(&executable)
        .current_dir(cwd)
        .args(["mcp", "list", "--json"])
        .output()?;
    if !list.status.success() {
        return Err(invalid(
            "Codex не смог проверить локальную конфигурацию MCP.",
        ));
    }
    #[derive(serde::Deserialize)]
    struct Server {
        name: String,
        transport: Transport,
    }
    #[derive(serde::Deserialize)]
    struct Transport {
        #[serde(rename = "type")]
        kind: String,
    }
    let servers: Vec<Server> = serde_json::from_slice(&list.stdout)?;
    let mut cmd = Command::new(executable);
    cmd.current_dir(cwd).args([
        "--no-daemon",
        "--model",
        MODEL,
        "--sandbox",
        "read-only",
        "-a",
        "never",
    ]);
    let mut server_entries = Vec::new();
    for server in &servers {
        // Some servers come from an optional plugin layer. When that layer is
        // disabled the remaining entry must still describe a valid transport.
        let disabled = match server.transport.kind.as_str() {
            "stdio" => r#"command="/usr/bin/false""#,
            "streamable_http" => r#"url="http://127.0.0.1""#,
            _ => return Err(invalid("Неизвестный тип подключения MCP в Codex.")),
        };
        server_entries.push(format!(
            "{}={{enabled=false,{disabled}}}",
            serde_json::to_string(&server.name)?
        ));
    }
    for f in [
        "apps",
        "plugins",
        "hooks",
        "shell_tool",
        "unified_exec",
        "multi_agent",
        "multi_agent_v2",
        "computer_use",
        "browser_use",
        "in_app_browser",
        "skill_search",
        "memories",
    ] {
        cmd.args(["--disable", f]);
    }
    cmd.args(["--enable", "skip_host_skill_discovery"]);
    for (k, v) in [
        ("model_provider", "\"openai\""),
        ("web_search", "\"disabled\""),
        ("project_doc_max_bytes", "0"),
        ("history.persistence", "\"none\""),
        ("tui.show_tooltips", "false"),
        ("suppress_unstable_features_warning", "true"),
        ("check_for_update_on_startup", "false"),
    ] {
        override_value(&mut cmd, k, v);
    }
    override_value(
        &mut cmd,
        "model_reasoning_effort",
        serde_json::to_string(EFFORT)?,
    );
    override_value(
        &mut cmd,
        "projects",
        format!(
            "{{{}={{trust_level=\"trusted\"}}}}",
            serde_json::to_string(&cwd.canonicalize()?)?
        ),
    );
    let engine = std::env::current_exe()?;
    let mcp = [
        "mcp",
        "--report-dir",
        report_dir
            .to_str()
            .ok_or_else(|| invalid("Недоступный путь отчёта"))?,
        "--project",
        field(info, "project"),
        "--scan",
        field(info, "scan"),
        "--desk",
        desk.to_str()
            .ok_or_else(|| invalid("Недоступный путь выбора"))?,
    ];
    // A fresh server name also prevents inherited working directories, arguments and env.
    let mut name = format!("qtclean_{}", std::process::id());
    while servers.iter().any(|s| s.name == name) {
        name.push('_');
    }
    server_entries.push(format!(
        "{name}={{command={},args={},enabled=true,default_tools_approval_mode=\"approve\"}}",
        serde_json::to_string(&engine)?,
        serde_json::to_string(&mcp)?
    ));
    override_value(
        &mut cmd,
        "mcp_servers",
        format!("{{{}}}", server_entries.join(",")),
    );
    let guide = fs::read_to_string(guide)?;
    let instructions = format!(
        "{guide}\nСводка открытого проекта из QtClean (JSON)\n{}",
        info["brief"]
    );
    override_value(
        &mut cmd,
        "developer_instructions",
        serde_json::to_string(&instructions)?,
    );
    Ok(cmd)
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

pub fn run(desk: &Path, guide: &Path, report_dir: &Path, parent: i32) -> io::Result<()> {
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
    while let Some(line) = question()? {
        let q = line.trim();
        if q.is_empty() {
            continue;
        }
        let info = read()?;
        fs::write(desk.with_extension("started"), b"1")?;
        let result = codex_command(desk, guide, report_dir, &info)
            .and_then(|mut cmd| cmd.arg("--").arg(q).status());
        match result {
            Ok(status) if status.success() => {
                println!("Диалог завершён. Введите вопрос для нового диалога.")
            }
            Ok(status) => println!("Codex завершился ({status}). Введите вопрос для повтора."),
            Err(error) => println!("{} Попробуйте ещё раз.", clean_text(&error.to_string())),
        }
    }
    Ok(())
}
