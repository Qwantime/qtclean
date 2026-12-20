#![cfg(unix)]
//! The project console against a stand-in for Claude Code. No real agent runs here.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;

// One conversation per process. Every question gets canned stream-json, and the stub
// interrupts the console the way Ctrl-C does while a turn is still running.
const STUB: &str = r#"#!/bin/bash
printf '%s\n' "$PWD" >> "$0.starts"
printf '%s\n' "$@" > "$0.args"
ps -o pgid= -p $$ > "$0.group"
ps -o pgid= -p $PPID > "$0.console-group"
# A command the agent left running. It holds none of the agent's pipes, so only a signal
# ends it.
sleep 30 < /dev/null > /dev/null 2>&1 &
printf '%s\n' "$!" > "$0.child"
say() {
  printf '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"%s"}}}\n' "$1"
}
turn=0
while IFS= read -r line; do
  turn=$((turn + 1))
  printf '%s\n' "$line" >> "$0.asked"
  printf '%s\n' '{"type":"system","subtype":"init","session_id":"s"}'
  # A dialog opens with the project brief, and a restarted process gets the earlier dialog
  # too. Only the question counts.
  asked="${line##*The owner asks}"
  case "${asked##*New question from the owner:}" in
    *inventory*)
      say 'Смотрю'
      printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"mcp__qtclean__inventory","input":{}}}}'
      printf '%s\n' '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"{}"}]}}'
      say "Ход $turn"
      printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"done","duration_ms":1200,"num_turns":2,"total_cost_usd":7,"model_usage_since_last_result":{"m":{"inputTokens":10,"outputTokens":20,"cacheReadInputTokens":300,"costUSD":0.004}}}' ;;
    *refuse*)
      printf '%s\n' '{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}' ;;
    *vanish*)
      say 'Начал'
      exit 3 ;;
    *interrupt*)
      kill -INT "$PPID"
      read -r -t 30 _
      exit 9 ;;
  esac
done
"#;

const FRESH: &str = "Диалог сохранён, следующий вопрос продолжит его.";

struct Terminal {
    _temp: TempDir,
    root: PathBuf,
    desk: PathBuf,
    brief: Value,
}

impl Terminal {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let desk = root.join("desk/desk.json");
        fs::create_dir(root.join("desk")).unwrap();
        let brief = json!({"name":"atlas","links":2,"sessions":1,
            "largest":[{"title":"atlas_pg","size":"42 ГБ"}]});
        let info = json!({"brief":brief,"project":"p","scan":"s"});
        fs::write(&desk, info.to_string()).unwrap();
        fs::write(root.join("guide.md"), "Отвечай по отчёту.").unwrap();
        Self {
            _temp: temp,
            root,
            desk,
            brief,
        }
    }

    /// Types the questions into the console, closes its input and returns the screen.
    fn ask(&self, claude: &Path, tuning: &[&str], questions: &[&str]) -> String {
        let mut console = Command::new(env!("CARGO_BIN_EXE_qtclean"))
            .args(["project-console", "--parent", "0", "--desk"])
            .arg(&self.desk)
            .arg("--guide")
            .arg(self.root.join("guide.md"))
            .arg("--report-dir")
            .arg(&self.root)
            .args(tuning)
            .env("HOME", &self.root)
            .env("QTCLEAN_CLAUDE", claude)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let typed = questions.join("\n") + "\n";
        console
            .stdin
            .take()
            .unwrap()
            .write_all(typed.as_bytes())
            .unwrap();
        let out = console.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
}

#[test]
fn claude_conversation_streams_survives_failures_and_restarts() {
    let terminal = Terminal::new();
    let root = &terminal.root;
    let stub = root.join("claude");
    fs::write(&stub, STUB).unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let shown = terminal.ask(
        &stub,
        &["--model", "haiku", "--effort", "low"],
        &[
            "inventory",
            "inventory again",
            "refuse",
            "inventory",
            "vanish",
            "interrupt",
            "inventory",
        ],
    );

    assert!(shown.contains("atlas_pg  ·  42 ГБ"), "{shown}");
    assert!(
        shown.contains(
            "Смотрю\n\u{1b}[38;2;163;182;199m· inventory\u{1b}[0m\nХод 1\n\u{1b}[38;2;163;182;199m2 с · токены 330 (из кэша 300) · ≈ $0.004\u{1b}[0m\n"
        ),
        "{shown}"
    );
    // The second answer comes from the same process. Every failure starts a new one.
    assert_eq!(shown.matches("Ход 2").count(), 1, "{shown}");
    assert_eq!(shown.matches("Ход 1").count(), 3, "{shown}");
    for note in [
        "Claude не смог ответить: Not logged in · Please run /login. Запустите claude в Терминале, проверьте вход и лимит подписки.",
        "Начал\nClaude Code завершился (exit status: 3), не закончив ответ. Запустите claude в Терминале и проверьте вход.",
        "Ответ остановлен.",
    ] {
        assert!(shown.contains(&format!("{note} {FRESH}")), "{shown}");
    }
    assert!(terminal.desk.with_extension("started").exists());

    let text = |name: &str| fs::read_to_string(root.join(name)).unwrap();
    // The owner can read the dialog after the terminal is gone, and every answered turn is
    // in the usage ledger. A process started after a failure is told what was said before.
    let dialogs = root.join("Dialogs/p");
    let saved = fs::read_dir(&dialogs).unwrap().next().unwrap().unwrap();
    let saved = fs::read_to_string(saved.path()).unwrap();
    let kinds = |kind: &str| saved.matches(&format!("\"kind\":\"{kind}\"")).count();
    assert_eq!(
        (
            kinds("dialog"),
            kinds("question"),
            kinds("usage"),
            kinds("ended")
        ),
        (1, 7, 4, 3),
        "{saved}"
    );
    assert!(saved.contains(r#""text":"· inventory""#) && saved.contains("Ход 2"));
    assert_eq!(text("usage.jsonl").lines().count(), 4);
    let asked = text("claude.asked");
    let asked: Vec<_> = asked.lines().collect();
    assert_eq!(asked.len(), 7);
    // A dialog opens with what QtClean knows about the project. A follow-up is the bare
    // question.
    let opening: Value = serde_json::from_str(asked[0]).unwrap();
    assert_eq!(
        opening["message"]["content"],
        format!(
            "# Project summary from QtClean (JSON)\n\n{}\nOwner's selection in the app: nothing selected.\n\n# The owner asks\n\ninventory",
            terminal.brief
        )
    );
    let follow_up: Value = serde_json::from_str(asked[1]).unwrap();
    assert_eq!(follow_up["message"]["content"], "inventory again");
    assert!(!asked[1].contains("restarted") && !asked[4].contains("restarted"));
    assert!(
        asked[3].contains("The agent process was restarted")
            && asked[3].contains(r#"{\"agent\":\"Смотрю\\nХод 2\",\"owner\":\"inventory again\"}"#)
            && asked[3].contains(r"New question from the owner:\ninventory"),
        "{}",
        asked[3]
    );
    let cwd = terminal.desk.parent().unwrap().to_str().unwrap();
    assert_eq!(text("claude.starts").lines().collect::<Vec<_>>(), [cwd; 4]);
    let args = text("claude.args");
    let args: Vec<_> = args.lines().collect();
    let after = |flag| args[args.iter().position(|a| *a == flag).unwrap() + 1];
    assert_eq!((after("--model"), after("--effort")), ("haiku", "low"));
    let prompt = args.iter().position(|a| *a == "--system-prompt").unwrap() + 1;
    assert_eq!(
        args[prompt..prompt + 3],
        [
            "Отвечай по отчёту.",
            "The answer is printed in a terminal as plain text. Write without Markdown.",
            "--input-format"
        ],
        "the instructions are the same for every project, so the prompt cache serves them"
    );
    // The agent leads its own process group, apart from the terminal's.
    assert_ne!(
        text("claude.group").trim(),
        text("claude.console-group").trim()
    );
    // The console is gone, and so is what its last agent left running.
    let child: i32 = text("claude.child").trim().parse().unwrap();
    let gone = (0..40).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        (unsafe { libc::kill(child, 0) }) == -1
    });
    assert!(gone, "a command of the agent outlived the console");
    let servers: Value = serde_json::from_str(after("--mcp-config")).unwrap();
    let server = &servers["mcpServers"]["qtclean"];
    assert_eq!(
        fs::canonicalize(server["command"].as_str().unwrap()).unwrap(),
        fs::canonicalize(env!("CARGO_BIN_EXE_qtclean")).unwrap()
    );
    assert_eq!(
        server["args"],
        json!([
            "mcp",
            "--report-dir",
            root,
            "--project",
            "p",
            "--desk",
            terminal.desk,
            "--guide",
            terminal.root.join("guide.md")
        ])
    );
}

#[test]
fn a_missing_claude_cli_is_explained_at_the_prompt() {
    let terminal = Terminal::new();
    let shown = terminal.ask(&terminal.root.join("absent"), &[], &["привет", "ещё раз"]);
    let note = "Claude Code не найден. Установите Claude Code и войдите: запустите claude в Терминале. Попробуйте ещё раз.";
    assert_eq!(shown.matches(note).count(), 2, "{shown}");
}

/// Ctrl-C at the prompt, where no answer is running, must not end the console: the screen
/// with the last answer would go with it.
#[test]
fn an_interrupt_at_the_idle_prompt_leaves_the_console_running() {
    use std::io::{BufRead, BufReader, Read};
    let terminal = Terminal::new();
    let stub = terminal.root.join("claude");
    fs::write(&stub, STUB).unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let mut console = Command::new(env!("CARGO_BIN_EXE_qtclean"))
        .args(["project-console", "--parent", "0", "--desk"])
        .arg(&terminal.desk)
        .arg("--guide")
        .arg(terminal.root.join("guide.md"))
        .arg("--report-dir")
        .arg(&terminal.root)
        .env("HOME", &terminal.root)
        .env("QTCLEAN_CLAUDE", &stub)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut screen = BufReader::new(console.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("Введите вопрос") {
        line.clear();
        assert!(screen.read_line(&mut line).unwrap() > 0);
    }
    for _ in 0..2 {
        unsafe { libc::kill(console.id() as i32, libc::SIGINT) };
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let mut typed = console.stdin.take().unwrap();
    typed.write_all("inventory\n".as_bytes()).unwrap();
    drop(typed);
    let mut rest = String::new();
    screen.read_to_string(&mut rest).unwrap();
    assert!(console.wait().unwrap().success());
    assert!(rest.contains("Ход 1"), "{rest}");
}
