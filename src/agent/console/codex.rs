//! Every question opens the Codex TUI in the terminal with the project server alone.
use super::{Journal, Launch, Provider};
use std::{io, path::PathBuf, process::Command};

const MODEL: &str = "gpt-6.2-sol";
const EFFORT: &str = "medium";

pub(super) struct Codex {
    model: String,
    effort: String,
}

pub(super) fn executable() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("Нет домашней папки"))?;
    [
        PathBuf::from("/opt/homebrew/bin/codex"),
        "/usr/local/bin/codex".into(),
        PathBuf::from(home).join(".local/bin/codex"),
        "/Applications/Codex.app/Contents/Resources/codex".into(),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| io::Error::other("Для диалога установите Codex CLI и войдите через ChatGPT."))
}

fn override_value(cmd: &mut Command, key: &str, value: impl AsRef<str>) {
    cmd.arg("-c").arg(format!("{key}={}", value.as_ref()));
}

impl Codex {
    pub(super) fn new(model: Option<String>, effort: Option<String>) -> Self {
        Self {
            model: model.unwrap_or_else(|| MODEL.into()),
            effort: effort.unwrap_or_else(|| EFFORT.into()),
        }
    }

    fn command(&self, launch: &Launch) -> io::Result<Command> {
        let executable = executable()?;
        let cwd = &launch.cwd;
        // Keep the existing subscription login. Disable inherited MCP servers individually:
        // Codex merges maps, including an empty mcp_servers override.
        let list = Command::new(&executable)
            .current_dir(cwd)
            .args(["mcp", "list", "--json"])
            .output()?;
        if !list.status.success() {
            return Err(io::Error::other(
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
            &self.model,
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
                _ => {
                    return Err(io::Error::other("Неизвестный тип подключения MCP в Codex."));
                }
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
            serde_json::to_string(&self.effort)?,
        );
        override_value(
            &mut cmd,
            "projects",
            format!(
                "{{{}={{trust_level=\"trusted\"}}}}",
                serde_json::to_string(&cwd.canonicalize()?)?
            ),
        );
        // A fresh server name also prevents inherited working directories, arguments and env.
        let mut name = format!("qtclean_{}", std::process::id());
        while servers.iter().any(|s| s.name == name) {
            name.push('_');
        }
        server_entries.push(format!(
            "{name}={{command={},args={},enabled=true,default_tools_approval_mode=\"approve\"}}",
            serde_json::to_string(&launch.engine)?,
            serde_json::to_string(&launch.mcp)?
        ));
        override_value(
            &mut cmd,
            "mcp_servers",
            format!("{{{}}}", server_entries.join(",")),
        );
        override_value(
            &mut cmd,
            "developer_instructions",
            serde_json::to_string(&format!("{}\n{}", launch.guide()?, launch.brief()))?,
        );
        Ok(cmd)
    }
}

impl Provider for Codex {
    // The TUI owns the screen: only the question is known here.
    fn answer(&mut self, launch: &Launch, question: &str, _: &mut Journal) -> io::Result<bool> {
        let status = self.command(launch)?.arg("--").arg(question).status()?;
        if status.success() {
            println!("Диалог завершён. Введите вопрос для нового диалога.");
        } else {
            println!("Codex завершился ({status}). Введите вопрос для повтора.");
        }
        Ok(status.success())
    }
}
