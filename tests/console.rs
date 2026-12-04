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
say() {
  printf '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"%s"}}}\n' "$1"
}
turn=0
while IFS= read -r line; do
  turn=$((turn + 1))
  printf '%s\n' '{"type":"system","subtype":"init","session_id":"s"}'
  case "$line" in
    *inventory*)
      say 'Смотрю'
      printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"mcp__qtclean__inventory","input":{}}}}'
      printf '%s\n' '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"{}"}]}}'
      say "Ход $turn"
      printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"done"}' ;;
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

const FRESH: &str = "Следующий вопрос начнёт новый диалог.";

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
        shown.contains("Смотрю\n\u{1b}[38;2;163;182;199m· inventory\u{1b}[0m\nХод 1\n"),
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
    let cwd = terminal.desk.parent().unwrap().to_str().unwrap();
    assert_eq!(text("claude.starts").lines().collect::<Vec<_>>(), [cwd; 4]);
    let args = text("claude.args");
    let args: Vec<_> = args.lines().collect();
    let after = |flag| args[args.iter().position(|a| *a == flag).unwrap() + 1];
    assert_eq!((after("--model"), after("--effort")), ("haiku", "low"));
    let prompt = args.iter().position(|a| *a == "--system-prompt").unwrap() + 1;
    assert_eq!(
        args[prompt..prompt + 4],
        [
            "Отвечай по отчёту.",
            "Сводка открытого проекта из QtClean (JSON)",
            terminal.brief.to_string().as_str(),
            "Ответ печатается в терминале как обычный текст. Пиши без разметки Markdown."
        ]
    );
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
            "--scan",
            "s",
            "--desk",
            terminal.desk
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
