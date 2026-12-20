//! One restic invocation: where the binary is, how the repository is named and opened, and
//! how restic's own failure becomes the engine's error.

use super::{
    keychain,
    process::{Ended, Feed, Sink, locate, run, tool},
    settings::{Compression, Password, Settings},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    io::{self, PipeWriter, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const INSTALL: &str = "Установите restic: brew install restic";
/// restic says why it failed in a few lines. A message for the owner holds this much of it.
const SAID: usize = 500;

/// restic's own words about a failure: its error messages in JSON mode and plain lines from
/// the helpers it ran.
fn reason(errors: &str) -> String {
    let mut said: Vec<String> = Vec::new();
    for line in errors.lines().map(str::trim) {
        let text = match serde_json::from_str::<Value>(line) {
            Ok(message) if message.is_object() => match message["message_type"].as_str() {
                Some("error") => message["error"]["message"]
                    .as_str()
                    .or(message["message"].as_str())
                    .map(str::to_owned),
                Some("exit_error") => message["message"].as_str().map(str::to_owned),
                _ => None,
            },
            _ => Some(line.to_owned()),
        };
        let text = text.unwrap_or_default().replace("Fatal: ", "");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() && !said.contains(&text) {
            said.push(text);
        }
    }
    // The first lines name the object, the last one is restic's verdict.
    if said.len() > 4 {
        said.drain(3..said.len() - 1);
    }
    let said = said.join("; ");
    match said.char_indices().nth(SAID) {
        Some((end, _)) => format!("{}…", &said[..end]),
        None => said,
    }
}

/// One line of progress for the app, from a status message of `restic backup` or
/// `restic restore`. restic leaves out a count that is still zero.
pub(super) fn step(stage: &str, item: &str, status: &Value) -> Value {
    let count = |saved: &str, restored: &str| {
        let done = status[saved].as_u64().or(status[restored].as_u64());
        done.unwrap_or(0)
    };
    let total = status["total_bytes"].as_u64();
    json!({
        "progress": stage,
        "item": item,
        // A stream has no known length, so it has no percentage either.
        "percent": total.map(|_| status["percent_done"].as_f64().unwrap_or(0.0)),
        "bytes_done": count("bytes_done", "bytes_restored"),
        "total_bytes": total,
        "files_done": count("files_done", "files_restored"),
        "total_files": status["total_files"].as_u64(),
    })
}

pub(super) struct Restic {
    binary: PathBuf,
    settings: Settings,
    /// A password the owner has just typed, before the keychain holds it.
    typed: Option<String>,
    /// restic keeps a cache of the repository's index for the next run.
    cached: bool,
}
impl Restic {
    /// The installed binary, or the instruction to install it.
    pub(super) fn binary() -> io::Result<PathBuf> {
        locate("restic").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, INSTALL))
    }
    pub(super) fn version(binary: &Path) -> io::Result<String> {
        let mut command = tool(binary);
        command.args(["version", "--json"]);
        let mut out = Vec::new();
        let mut keep = |line: &[u8]| out.extend_from_slice(line);
        let limit = Some(Duration::from_secs(10));
        run(command, Feed::Nothing, Sink::Lines(&mut keep), limit)?;
        let answer: Value = serde_json::from_slice(&out)?;
        answer["version"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other("restic не назвал свою версию."))
    }
    pub(super) fn with(settings: Settings, typed: Option<String>) -> io::Result<Self> {
        Ok(Self {
            binary: Self::binary()?,
            settings,
            typed,
            cached: true,
        })
    }
    /// The repository of one export or import, in a work folder that is gone after the run:
    /// it opens with the password the owner typed, and restic keeps no cache of it.
    pub(super) fn apart(
        folder: &Path,
        compression: Compression,
        password: String,
    ) -> io::Result<Self> {
        let repo = folder
            .to_str()
            .ok_or_else(|| io::Error::other("Путь к папке выгрузки записан не в UTF-8."))?;
        let settings = Settings::new(repo, Password::None, compression)?;
        let restic = Self::with(settings, Some(password))?;
        Ok(Self {
            cached: false,
            ..restic
        })
    }
    /// The repository this app's folder is set up with.
    pub(super) fn open(config: &Path) -> io::Result<Self> {
        let settings = Settings::load(config)?.ok_or_else(|| {
            io::Error::other("Хранилище не настроено. Сначала выполните настройку (vault setup).")
        })?;
        Self::with(settings, None)
    }
    /// The folder that holds the repository.
    pub(super) fn folder(&self) -> &Path {
        self.settings.folder()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = tool(&self.binary);
        command
            .env("RESTIC_PROGRESS_FPS", "4")
            .args(["--json", "--repo", &self.settings.repo])
            .args(["--compression", self.settings.compression.flag()]);
        if !self.cached {
            command.arg("--no-cache");
        }
        match (&self.typed, self.settings.password) {
            // restic reads a typed password from its input.
            (Some(_), _) => {}
            (None, Password::None) => {
                command.arg("--insecure-no-password");
            }
            (None, Password::Keychain) => {
                command.args([
                    "--password-command",
                    &keychain::command(&self.settings.repo),
                ]);
            }
        }
        command.args(args);
        command
    }
    fn exec(&self, args: &[&str], sink: Sink, limit: Option<Duration>) -> io::Result<Ended> {
        let line = self.typed.as_ref().map(|password| format!("{password}\n"));
        let feed = match &line {
            Some(line) => Feed::Text(line.as_bytes()),
            None => Feed::Nothing,
        };
        run(self.command(args), feed, sink, limit)
    }
    /// What restic itself said about how a run went wrong.
    pub(super) fn said(ended: &Ended) -> String {
        reason(&ended.errors)
    }
    /// The engine's error for a run that restic did not finish.
    pub(super) fn fail(&self, ended: &Ended) -> io::Error {
        let said = Self::said(ended);
        let summary = match ended.code {
            Some(10) => format!("Хранилище не найдено: {}.", self.settings.repo),
            Some(11) => "Хранилище занято другой операцией restic. Дождитесь её окончания и \
                         повторите."
                .into(),
            Some(12) => "Пароль к хранилищу не подошёл.".into(),
            _ if said.contains("Resolving password failed") => {
                "Не удалось взять пароль хранилища из связки ключей. Выполните настройку заново."
                    .into()
            }
            _ => "restic завершился с ошибкой.".to_owned(),
        };
        if said.is_empty() {
            io::Error::other(summary)
        } else {
            io::Error::other(format!("{summary} Ответ restic: {said}"))
        }
    }

    /// Whether the repository exists and opens with this password.
    pub(super) fn exists(&self) -> io::Result<bool> {
        let ended = self.exec(&["cat", "config"], Sink::Lines(&mut |_| {}), None)?;
        match ended.code {
            Some(0) => Ok(true),
            Some(10) => Ok(false),
            _ => Err(self.fail(&ended)),
        }
    }
    /// Whether the password opens the repository that is there.
    pub(super) fn opens(&self) -> io::Result<bool> {
        let ended = self.exec(&["cat", "config"], Sink::Lines(&mut |_| {}), None)?;
        match ended.code {
            Some(0) => Ok(true),
            Some(12) => Ok(false),
            _ => Err(self.fail(&ended)),
        }
    }
    /// Every line a successful command prints.
    pub(super) fn each(
        &self,
        args: &[&str],
        each: &mut (dyn FnMut(&[u8]) + Send),
        limit: Option<Duration>,
    ) -> io::Result<()> {
        let ended = self.exec(args, Sink::Lines(each), limit)?;
        if ended.code == Some(0) {
            Ok(())
        } else {
            Err(self.fail(&ended))
        }
    }
    /// The one JSON document a successful command prints.
    pub(super) fn json<T: DeserializeOwned>(
        &self,
        args: &[&str],
        limit: Option<Duration>,
    ) -> io::Result<T> {
        let mut out = Vec::new();
        self.each(args, &mut |line| out.extend_from_slice(line), limit)?;
        serde_json::from_slice(&out)
            .map_err(|e| io::Error::other(format!("restic ответил непонятно: {e}")))
    }
    /// Runs a long command, passes its progress on as one JSON object per line and returns
    /// how it ended with the summary it printed. The caller judges the exit code.
    pub(super) fn follow<T: DeserializeOwned>(
        &self,
        args: &[&str],
        (stage, item): (&str, &str),
        progress: &mut (dyn Write + Send),
    ) -> io::Result<(Ended, Option<T>)> {
        let mut summary = None;
        let mut each = |line: &[u8]| {
            let message = serde_json::from_slice::<Value>(line).unwrap_or_default();
            match message["message_type"].as_str() {
                Some("status") => {
                    let _ = writeln!(progress, "{}", step(stage, item, &message));
                }
                Some("summary") => summary = Some(message),
                _ => {}
            }
        };
        let ended = self.exec(args, Sink::Lines(&mut each), None)?;
        Ok((ended, summary.and_then(|s| serde_json::from_value(s).ok())))
    }
    /// Writes one file of a snapshot into a pipe. Without a pipe the file is only read, which
    /// proves it can be: restic checks the hash of every block it reads.
    pub(super) fn dump(
        &self,
        snapshot: &str,
        file: &str,
        into: Option<PipeWriter>,
    ) -> io::Result<()> {
        let sink = into.map_or(Sink::Nowhere, Sink::Pipe);
        let ended = self.exec(&["dump", snapshot, file], sink, None)?;
        if ended.code == Some(0) {
            Ok(())
        } else {
            Err(self.fail(&ended))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_in_restics_own_words() {
        let errors = concat!(
            "subprocess /bin/sh: tar: boom\n",
            r#"{"message_type":"error","error":{"message":"failed to save /v.tar: Fatal: command failed: exit status 2"},"during":"archival","item":"/v.tar"}"#,
            "\n",
            r#"{"message_type":"status","percent_done":1}"#,
            "\n",
            r#"{"message_type":"exit_error","code":1,"message":"Fatal: unable to save snapshot:\nno result"}"#,
            "\n",
        );
        assert_eq!(
            reason(errors),
            "subprocess /bin/sh: tar: boom; failed to save /v.tar: command failed: exit status 2; \
             unable to save snapshot: no result"
        );
        let many: String = (0..9).map(|n| format!("line {n}\n")).collect();
        assert_eq!(reason(&many), "line 0; line 1; line 2; line 8");
        let long = reason(&"я".repeat(SAID + 40));
        assert_eq!(long.chars().count(), SAID + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn progress_keeps_the_same_shape_for_a_folder_a_stream_and_a_restore() {
        let folder = json!({"message_type": "status", "percent_done": 0.25, "total_files": 30,
            "files_done": 2, "total_bytes": 600, "bytes_done": 150, "current_files": ["/a"]});
        assert_eq!(
            step("backup", "project", &folder),
            json!({"progress": "backup", "item": "project", "percent": 0.25, "bytes_done": 150,
                "total_bytes": 600, "files_done": 2, "total_files": 30})
        );
        let stream = json!({"message_type": "status", "percent_done": 0, "total_files": 1,
            "bytes_done": 46310496, "current_files": ["/docker-volumes/pg.tar"]});
        assert_eq!(
            step("backup", "volume:pg", &stream),
            json!({"progress": "backup", "item": "volume:pg", "percent": null,
                "bytes_done": 46310496, "total_bytes": null, "files_done": 0, "total_files": 1})
        );
        let restore = json!({"message_type": "status", "percent_done": 0.5, "total_files": 31,
            "files_restored": 10, "total_bytes": 600, "bytes_restored": 300});
        let line = step("restore", "files", &restore);
        assert_eq!(
            (&line["bytes_done"], &line["files_done"]),
            (&json!(300), &json!(10))
        );
        assert!(!line.to_string().contains('\n'));
    }

    #[test]
    fn a_known_exit_code_gets_a_plain_explanation() {
        let settings = Settings::new("/b", Password::None, Default::default()).unwrap();
        let restic = Restic {
            binary: "/nowhere/restic".into(),
            settings,
            typed: None,
            cached: true,
        };
        let told = |code, errors: &str| {
            restic
                .fail(&Ended {
                    code: Some(code),
                    errors: errors.into(),
                })
                .to_string()
        };
        assert_eq!(told(10, ""), "Хранилище не найдено: /b.");
        assert!(told(11, "locked by PID 7").starts_with("Хранилище занято"));
        assert!(told(11, "locked by PID 7").ends_with("Ответ restic: locked by PID 7"));
        assert!(told(12, "").starts_with("Пароль к хранилищу не подошёл"));
        assert!(told(1, "Resolving password failed: exit status 44").contains("связки ключей"));
        assert!(told(1, "boom").starts_with("restic завершился с ошибкой. Ответ restic: boom"));
    }

    #[test]
    fn a_typed_password_travels_on_the_input_alone() {
        let settings = Settings::new("/out/.w/repo", Password::None, Compression::Max).unwrap();
        let restic = Restic {
            binary: "/nowhere/restic".into(),
            settings,
            typed: Some("harbor-secret-42".into()),
            cached: false,
        };
        let command = restic.command(&["backup", "/Work/harbor"]);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        assert_eq!(
            args.join(" "),
            "--json --repo /out/.w/repo --compression max --no-cache backup /Work/harbor"
        );
        let told = command
            .get_envs()
            .map(|(key, value)| format!("{key:?}={value:?}"));
        assert!(!told.collect::<String>().contains("harbor-secret"));
    }
}
