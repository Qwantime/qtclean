//! One print-mode Claude Code process holds the whole conversation. The interactive TUI
//! would stop at its folder trust dialog in every fresh terminal directory.
use super::{Journal, Launch, Provider, clean_text, journal::Spent, printable};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicI32, Ordering},
};

const MODEL: &str = "opus";
const EFFORT: &str = "high";
/// Inspection that changes nothing runs without a question to the owner. Everything else
/// goes to the `approve` tool of the project server.
const READ_ONLY: &[&str] = &[
    "Read",
    "Glob",
    "Grep",
    "Bash(ls *)",
    "Bash(du *)",
    "Bash(df *)",
    "Bash(stat *)",
    "Bash(file *)",
    "Bash(wc *)",
    "Bash(docker ps *)",
    "Bash(docker images *)",
    "Bash(docker inspect *)",
    "Bash(docker system df *)",
    "Bash(docker volume ls *)",
    "Bash(docker volume inspect *)",
    "Bash(docker compose ps *)",
    "Bash(docker compose ls *)",
    "Bash(git status *)",
    "Bash(git log *)",
    "Bash(git worktree list *)",
];
const SERVER: &str = "qtclean";
/// Paths of one trash call printed in the terminal. The request in the app lists them all.
const SHOWN: usize = 6;
const MUTED: &str = "\x1b[38;2;163;182;199m";
const RESET: &str = "\x1b[0m";
const FRESH: &str = "Диалог сохранён, следующий вопрос продолжит его.";
// The stream is printed as it arrives. Nothing here renders Markdown.
const PLAIN: &str = "The answer is printed in a terminal as plain text. Write without Markdown.";

fn missing() -> io::Error {
    io::Error::other(
        "Claude Code не найден. Установите Claude Code и войдите: запустите claude в Терминале.",
    )
}

pub(super) fn executable() -> io::Result<PathBuf> {
    if let Some(chosen) = std::env::var_os("QTCLEAN_CLAUDE") {
        return Ok(chosen.into());
    }
    let home = PathBuf::from(
        std::env::var_os("HOME").ok_or_else(|| io::Error::other("Нет домашней папки"))?,
    );
    places(&home)
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(missing)
}
/// Where Claude Code is installed, in turn: Homebrew, the native installer, its own local
/// install, and npm under Volta, Bun or nvm, the newest Node version of nvm first.
fn places(home: &Path) -> Vec<PathBuf> {
    let mut places = vec![
        PathBuf::from("/opt/homebrew/bin/claude"),
        "/usr/local/bin/claude".into(),
        home.join(".local/bin/claude"),
        home.join(".claude/local/claude"),
        home.join(".volta/bin/claude"),
        home.join(".bun/bin/claude"),
    ];
    let versions = std::fs::read_dir(home.join(".nvm/versions/node")).into_iter();
    let versions = versions
        .flatten()
        .flatten()
        .map(|v| v.path().join("bin/claude"));
    let changed = |path: &PathBuf| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut nvm: Vec<(Option<std::time::SystemTime>, PathBuf)> =
        versions.map(|path| (changed(&path), path)).collect();
    nvm.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    places.extend(nvm.into_iter().map(|(_, path)| path));
    places
}

fn servers(engine: &str, mcp: &[String]) -> Value {
    json!({"mcpServers": {SERVER: {"command": engine, "args": mcp}}})
}

fn arguments(
    model: &str,
    effort: &str,
    servers: &Value,
    instructions: &str,
    project: &str,
) -> Vec<String> {
    let servers = servers.to_string();
    let tools = format!("mcp__{SERVER}");
    let approve = format!("mcp__{SERVER}__approve");
    let mut list: Vec<String> = [
        "-p",
        "--model",
        model,
        "--effort",
        effort,
        // The subscription login stays. User settings, plugins, hooks and skills do not load.
        // --safe-mode would drop the project server too and --bare would demand an API key.
        "--setting-sources",
        "",
        // The agent works with a shell and file reading inside the project. What changes
        // anything is put to the owner through the project server.
        "--tools",
        "Bash,Read,Glob,Grep",
        "--add-dir",
        project,
        "--disable-slash-commands",
        "--strict-mcp-config",
        "--mcp-config",
        &servers,
        "--permission-mode",
        "default",
        "--permission-prompt-tool",
        &approve,
        "--no-session-persistence",
        "--system-prompt",
        instructions,
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--allowedTools",
        &tools,
    ]
    .map(String::from)
    .into();
    list.extend(READ_ONLY.iter().map(|rule| rule.to_string()));
    list
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Message {
    StreamEvent {
        event: Stream,
    },
    /// A finished block of the answer. It carries the complete input of a tool call.
    Assistant {
        message: Value,
    },
    Result {
        #[serde(default)]
        is_error: bool,
        #[serde(default)]
        result: Value,
    },
    /// How much of the subscription's windows is used. Arrives once a conversation.
    RateLimitEvent {
        rate_limit_info: Value,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Stream {
    ContentBlockStart {
        content_block: Block,
    },
    ContentBlockDelta {
        delta: Delta,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
    ToolUse {
        name: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    TextDelta {
        text: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, PartialEq)]
enum Ending {
    Answered(Spent),
    Refused(String),
    Closed,
    Stopped,
}

/// The visible side of a turn. It remembers whether the cursor stands inside a line, and
/// keeps what was said and done for the journal.
struct Transcript<W: Write> {
    out: W,
    midline: bool,
    said: String,
    steps: Vec<String>,
    limits: Option<Value>,
}

impl<W: Write> Transcript<W> {
    fn new(out: W) -> Self {
        Self {
            out,
            midline: false,
            said: String::new(),
            steps: Vec::new(),
            limits: None,
        }
    }

    // Tool results quote file names. Their control sequences must not reach the terminal.
    fn text(&mut self, text: &str) -> io::Result<()> {
        let shown: String = text
            .chars()
            .filter(|c| matches!(c, '\n' | '\t') || printable(*c))
            .collect();
        if let Some(last) = shown.chars().last() {
            self.midline = last != '\n';
        }
        self.said += &shown;
        self.out.write_all(shown.as_bytes())?;
        self.out.flush()
    }

    fn finish(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.midline) {
            self.said.push('\n');
            self.out.write_all(b"\n")?;
        }
        self.out.flush()
    }

    fn line(&mut self, text: &str) -> io::Result<()> {
        self.finish()?;
        writeln!(self.out, "{text}")?;
        self.out.flush()
    }

    /// What was done and said in the turn goes to the journal, however the turn ended.
    fn record(&self, journal: &mut Journal) {
        journal.answer(&self.steps, &self.said);
        if let Some(limits) = &self.limits {
            journal.limits(limits);
        }
    }

    /// A tool call or a command, shown muted and remembered.
    fn step(&mut self, text: &str) -> io::Result<()> {
        self.steps.push(text.trim_start().to_owned());
        self.line(&format!("{MUTED}{text}{RESET}"))
    }

    /// Renders one stream-json line. Returns how the turn ended once its result arrives.
    fn event(&mut self, line: &[u8]) -> io::Result<Option<Ending>> {
        let Ok(message) = serde_json::from_slice(line) else {
            return Ok(None);
        };
        match message {
            Message::StreamEvent {
                event:
                    Stream::ContentBlockDelta {
                        delta: Delta::TextDelta { text },
                    },
            } => self.text(&text)?,
            Message::StreamEvent {
                event:
                    Stream::ContentBlockStart {
                        content_block: Block::ToolUse { name },
                    },
            } => {
                let prefix = format!("mcp__{SERVER}__");
                let tool = clean_text(name.strip_prefix(&prefix).unwrap_or(&name));
                self.step(&format!("· {tool}"))?;
            }
            // The owner sees what runs, including commands that need no approval.
            Message::Assistant { message } => {
                for call in message["content"].as_array().into_iter().flatten() {
                    let input = &call["input"];
                    let mut shown = Vec::new();
                    match call["name"].as_str().unwrap_or_default() {
                        "Bash" => shown.extend(input["command"].as_str().map(|c| format!("$ {c}"))),
                        name if name.ends_with("__trash") => {
                            let paths = input["paths"].as_array().map(Vec::as_slice);
                            let paths = paths.unwrap_or_default();
                            shown.extend(
                                paths
                                    .iter()
                                    .take(SHOWN)
                                    .filter_map(Value::as_str)
                                    .map(|p| format!("→ {p}")),
                            );
                            if paths.len() > SHOWN {
                                shown.push(format!("→ и ещё {}", paths.len() - SHOWN));
                            }
                        }
                        _ => {}
                    }
                    for text in shown {
                        let first = text.lines().next().unwrap_or_default();
                        self.step(&format!("  {}", clean_text(first)))?;
                    }
                }
            }
            Message::Result {
                is_error: false, ..
            } => {
                let whole: Value = serde_json::from_slice(line).unwrap_or_default();
                return Ok(Some(Ending::Answered(Spent::read(&whole))));
            }
            Message::Result { result, .. } => {
                let reason = result.as_str().unwrap_or_default();
                return Ok(Some(Ending::Refused(reason.into())));
            }
            Message::RateLimitEvent { rate_limit_info } => self.limits = Some(rate_limit_info),
            _ => {}
        }
        Ok(None)
    }
}

// The open conversation's process group, and whether the owner asked to stop a turn.
// The agent is the leader of its own group: a signal that one of its commands aims at a
// whole group cannot take the terminal down, and stopping the agent stops its commands.
static AGENT: AtomicI32 = AtomicI32::new(0);
static PRESSED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn signal_agent(signal: libc::c_int) {
    let pid = AGENT.load(Ordering::SeqCst);
    if pid > 0 {
        unsafe {
            libc::kill(-pid, signal);
        }
    }
}

#[cfg(unix)]
extern "C" fn interrupt(_: libc::c_int) {
    let again = PRESSED.swap(true, Ordering::SeqCst);
    signal_agent(if again { libc::SIGKILL } else { libc::SIGTERM });
}

/// The terminal is closing. Its hangup reaches the console's group alone.
#[cfg(unix)]
extern "C" fn leave(signal: libc::c_int) {
    signal_agent(libc::SIGTERM);
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// Ctrl-C stops a running answer. At the prompt nothing runs, and the default action would
/// end the console together with the answer the owner has not read yet.
pub(super) fn guard() {
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGINT, libc::SIG_IGN);
    }
    follow();
}

/// A console that is told to end takes its agent along. Without this a `timeout` around
/// one headless question would leave the agent working.
pub(super) fn follow() {
    #[cfg(unix)]
    unsafe {
        for signal in [libc::SIGHUP, libc::SIGTERM] {
            libc::signal(signal, leave as *const () as libc::sighandler_t);
        }
    }
}

/// Ctrl-C reaches the whole foreground group. During a turn it has to end the agent and
/// spare the console. A handler function does both: unlike SIG_IGN it is reset by exec,
/// so the agent keeps the default disposition.
struct Watch {
    #[cfg(unix)]
    before: libc::sighandler_t,
}

impl Watch {
    fn start() -> Self {
        PRESSED.store(false, Ordering::SeqCst);
        Self {
            #[cfg(unix)]
            before: unsafe {
                libc::signal(libc::SIGINT, interrupt as *const () as libc::sighandler_t)
            },
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::signal(libc::SIGINT, self.before);
        }
    }
}

struct Conversation {
    process: Child,
    questions: ChildStdin,
    events: BufReader<ChildStdout>,
}

/// However the console lets a conversation go (a failed turn, the end of input, an early
/// return), the agent and the commands it started go with it.
impl Drop for Conversation {
    fn drop(&mut self) {
        self.close();
    }
}

impl Conversation {
    fn start(launch: &Launch, model: &str, effort: &str) -> io::Result<Self> {
        let servers = servers(&launch.engine, &launch.mcp);
        let instructions = format!("{}\n{PLAIN}", launch.guide()?);
        let mut command = Command::new(executable()?);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut process = command
            .current_dir(&launch.cwd)
            .args(arguments(
                model,
                effort,
                &servers,
                &instructions,
                &launch.project,
            ))
            // The owner may take minutes to answer a request shown in the app.
            .env("MCP_TOOL_TIMEOUT", "960000")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => missing(),
                _ => io::Error::other(format!("Claude Code не запустился: {error}.")),
            })?;
        let pipes = process.stdin.take().zip(process.stdout.take());
        let (questions, answers) = pipes.ok_or_else(|| io::Error::other("Нет канала Claude"))?;
        AGENT.store(process.id() as i32, Ordering::SeqCst);
        Ok(Self {
            process,
            questions,
            events: BufReader::new(answers),
        })
    }

    fn turn(&mut self, question: &str, page: &mut Transcript<impl Write>) -> Ending {
        let ending = self.exchange(question, page);
        match ending {
            _ if PRESSED.load(Ordering::SeqCst) => Ending::Stopped,
            Ok(ending) => ending,
            Err(_) => Ending::Closed,
        }
    }

    fn exchange(
        &mut self,
        question: &str,
        page: &mut Transcript<impl Write>,
    ) -> io::Result<Ending> {
        let message = json!({"type":"user","message":{"role":"user","content":question}});
        writeln!(self.questions, "{message}")?;
        self.questions.flush()?;
        let mut line = Vec::new();
        while !PRESSED.load(Ordering::SeqCst) {
            line.clear();
            if self.events.read_until(b'\n', &mut line)? == 0 {
                return Ok(Ending::Closed);
            }
            if let Some(ending) = page.event(&line)? {
                return Ok(ending);
            }
        }
        Ok(Ending::Stopped)
    }

    /// Ends the agent's group and reports how the agent process left. Safe to call twice:
    /// the group is forgotten once it was signalled, and a reaped child is not killed again.
    fn close(&mut self) -> String {
        #[cfg(unix)]
        signal_agent(libc::SIGKILL);
        AGENT.store(0, Ordering::SeqCst);
        let _ = self.process.kill();
        self.process
            .wait()
            .map_or_else(|error| error.to_string(), |status| status.to_string())
    }
}

pub(super) struct Claude {
    model: String,
    effort: String,
    conversation: Option<Conversation>,
}

impl Claude {
    pub(super) fn new(model: Option<String>, effort: Option<String>) -> Self {
        Self {
            model: model.unwrap_or_else(|| MODEL.into()),
            effort: effort.unwrap_or_else(|| EFFORT.into()),
            conversation: None,
        }
    }
}

impl Provider for Claude {
    fn answer(
        &mut self,
        launch: &Launch,
        question: &str,
        journal: &mut Journal,
    ) -> io::Result<bool> {
        let _watch = Watch::start();
        let (mut conversation, asked) = match self.conversation.take() {
            Some(open) => (open, question.to_owned()),
            // A dialog opens with the project brief, then what was said before a restart.
            None => (
                Conversation::start(launch, &self.model, &self.effort)?,
                format!(
                    "{}\n\n# The owner asks\n\n{}",
                    launch.brief(),
                    journal.resumed(question)
                ),
            ),
        };
        let mut page = Transcript::new(io::stdout().lock());
        let ending = conversation.turn(&asked, &mut page);
        page.record(journal);
        if let Ending::Answered(spent) = ending {
            self.conversation = Some(conversation);
            journal.spent(&spent, &self.model, &self.effort);
            page.line(&format!("{MUTED}{}{RESET}", spent.line()))?;
            return Ok(true);
        }
        let status = conversation.close();
        let note = match ending {
            Ending::Refused(reason) => {
                let reason = clean_text(reason.trim_end_matches('.'));
                let cause = if reason.is_empty() {
                    reason
                } else {
                    format!(": {reason}")
                };
                format!(
                    "Claude не смог ответить{cause}. Запустите claude в Терминале, проверьте вход и лимит подписки. {FRESH}"
                )
            }
            Ending::Stopped => format!("Ответ остановлен. {FRESH}"),
            _ => format!(
                "Claude Code завершился ({status}), не закончив ответ. Запустите claude в Терминале и проверьте вход. {FRESH}"
            ),
        };
        journal.ended(&note);
        page.line(&note)?;
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_is_looked_for_also_where_volta_bun_and_nvm_install_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let nvm = home.join(".nvm/versions/node");
        for version in ["v20.1.0", "v22.3.0"] {
            std::fs::create_dir_all(nvm.join(version).join("bin")).unwrap();
            std::fs::write(nvm.join(version).join("bin/claude"), "").unwrap();
        }
        let places = places(home);
        assert_eq!(
            places[2..6],
            [
                home.join(".local/bin/claude"),
                home.join(".claude/local/claude"),
                home.join(".volta/bin/claude"),
                home.join(".bun/bin/claude"),
            ]
        );
        let nvm: Vec<&Path> = places[6..]
            .iter()
            .map(|path| path.strip_prefix(&nvm).unwrap())
            .collect();
        assert_eq!(nvm.len(), 2);
        assert!(
            nvm.iter().all(|path| path.ends_with("bin/claude")),
            "{nvm:?}"
        );
    }

    #[test]
    fn arguments_isolate_the_agent_and_keep_one_streaming_conversation() {
        let mcp = ["mcp", "--desk", "/tmp/qc/desk.json"].map(String::from);
        let servers = servers("/Apps/QtClean.app/Contents/MacOS/qtclean-engine", &mcp);
        assert_eq!(
            servers,
            json!({"mcpServers":{"qtclean":{
                "command":"/Apps/QtClean.app/Contents/MacOS/qtclean-engine",
                "args":["mcp","--desk","/tmp/qc/desk.json"]}}})
        );
        let expected = [
            "-p",
            "--model",
            "opus",
            "--effort",
            "medium",
            "--setting-sources",
            "",
            "--tools",
            "Bash,Read,Glob,Grep",
            "--add-dir",
            "/Work/atlas",
            "--disable-slash-commands",
            "--strict-mcp-config",
            "--mcp-config",
            &servers.to_string(),
            "--permission-mode",
            "default",
            "--permission-prompt-tool",
            "mcp__qtclean__approve",
            "--no-session-persistence",
            "--system-prompt",
            "guide\nbrief",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--include-partial-messages",
            "--verbose",
            "--allowedTools",
            "mcp__qtclean",
        ];
        let built = arguments("opus", "medium", &servers, "guide\nbrief", "/Work/atlas");
        assert_eq!(built[..expected.len()], expected);
        // Only inspection is allowed outright. A command that changes anything has no rule.
        assert_eq!(built[expected.len()..], *READ_ONLY);
        assert!(
            !READ_ONLY
                .iter()
                .any(|rule| rule.contains("rm") || rule == &"Bash")
        );
        let tuned = Claude::new(Some("haiku".into()), None);
        assert_eq!(
            (tuned.model.as_str(), tuned.effort.as_str()),
            ("haiku", EFFORT)
        );
    }

    fn play(lines: &[&str]) -> (String, Vec<Ending>) {
        let mut page = Transcript::new(Vec::new());
        let endings = lines
            .iter()
            .filter_map(|line| page.event(line.as_bytes()).unwrap())
            .collect();
        (String::from_utf8(page.out).unwrap(), endings)
    }

    #[test]
    fn a_turn_streams_text_marks_tool_calls_and_ends_on_its_result() {
        let (shown, endings) = play(&[
            r#"{"type":"system","subtype":"init","tools":["mcp__qtclean__inventory"]}"#,
            r#"{"type":"stream_event","event":{"type":"message_start","message":{}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Смотрю "}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"связи"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"mcp__qtclean__inventory","input":{}}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{}"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Смотрю связи"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"[]"}]}}"#,
            "warning printed by a wrapper",
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"Bash"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Готово.\n"}}}"#,
            r#"{"uuid":"u","is_error":false,"result":"Готово.","subtype":"success","type":"result"}"#,
        ]);
        assert_eq!(
            shown,
            format!("Смотрю связи\n{MUTED}· inventory{RESET}\n{MUTED}· Bash{RESET}\nГотово.\n")
        );
        assert_eq!(endings, [Ending::Answered(Spent::default())]);
    }

    #[test]
    fn terminal_controls_in_agent_text_are_dropped() {
        let text = json!({"type":"stream_event","event":{"type":"content_block_delta",
            "delta":{"type":"text_delta","text":"a\u{1b}[2J\u{202e}b\r\n\tc"}}});
        let tool = json!({"type":"stream_event","event":{"type":"content_block_start",
            "content_block":{"type":"tool_use","name":"mcp__qtclean__in\u{1b}[31mspect"}}});
        let (shown, _) = play(&[&text.to_string(), &tool.to_string()]);
        assert_eq!(shown, format!("a[2Jb\n\tc\n{MUTED}· in[31mspect{RESET}\n"));
    }

    #[test]
    fn an_error_result_ends_the_turn_with_its_reason() {
        let refused = r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#;
        let silent = r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#;
        assert_eq!(
            play(&[refused, silent]).1,
            [
                Ending::Refused("Not logged in · Please run /login".into()),
                Ending::Refused(String::new())
            ]
        );
    }
}
