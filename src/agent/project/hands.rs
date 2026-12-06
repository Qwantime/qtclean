//! The agent's working rights. A change to the owner's files passes the engine's own checks
//! and the owner: the app shows the exact request and writes the answer next to the desk.
use super::Desk;
use crate::{
    agent::{field, invalid},
    disk,
    model::{digest, now},
    owner,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs, io,
    io::Write,
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// The owner may be away from the screen for a while.
const PATIENCE: Duration = Duration::from_secs(900);

#[derive(Deserialize)]
struct Answer {
    id: String,
    allow: bool,
}

impl Desk {
    /// `read` keeps the agent to inspection, `ask` routes every change to the owner and
    /// `full` is the owner's standing permission. The app answers in both of the latter.
    fn reads_only(&self) -> io::Result<bool> {
        let desk: Value = serde_json::from_slice(&disk::small_file(&self.selection, 1024 * 1024)?)?;
        Ok(desk["access"] == "read")
    }
    /// Shows one request to the owner and waits for the answer.
    fn ask(&self, mut request: Value) -> io::Result<bool> {
        if self.reads_only()? {
            return Ok(false);
        }
        let seed = (
            std::process::id(),
            now(),
            Instant::now().elapsed().as_nanos(),
            &request,
        );
        let id = digest(&serde_json::to_vec(&seed)?)[..16].to_owned();
        request["id"] = json!(id);
        let (ask, answer) = (
            self.selection.with_extension("ask"),
            self.selection.with_extension("answer"),
        );
        let _ = fs::remove_file(&answer);
        let draft = self.selection.with_extension("ask.tmp");
        fs::write(&draft, serde_json::to_vec(&request)?)?;
        fs::rename(draft, &ask)?;
        let deadline = Instant::now() + PATIENCE;
        let decision = loop {
            if let Ok(raw) = disk::small_file(&answer, 4096)
                && let Ok(reply) = serde_json::from_slice::<Answer>(&raw)
                && reply.id == id
            {
                break reply.allow;
            }
            // A closed terminal takes its desk away: nobody is left to answer.
            if Instant::now() >= deadline || !self.selection.exists() {
                break false;
            }
            thread::sleep(Duration::from_millis(120));
        };
        let _ = fs::remove_file(&ask);
        let _ = fs::remove_file(&answer);
        Ok(decision)
    }
    /// Claude Code sends here every tool call its own rules do not allow outright.
    pub(in crate::agent) fn approve(&self, args: &Value) -> io::Result<Value> {
        let input = &args["input"];
        let command = input["command"].as_str().unwrap_or_default();
        let detail = if command.is_empty() {
            input.to_string()
        } else {
            command.to_owned()
        };
        let allowed = self.ask(json!({
            "kind": "command",
            "tool": field(args, "tool_name"),
            "detail": detail.chars().take(6000).collect::<String>(),
            "note": input["description"].as_str().unwrap_or_default(),
        }))?;
        Ok(if allowed {
            json!({"behavior": "allow", "updatedInput": input})
        } else if self.reads_only()? {
            json!({"behavior": "deny", "message": "Владелец открыл агенту только чтение. Чтобы выполнять команды, он меняет доступ в меню агента QtClean."})
        } else {
            json!({"behavior": "deny", "message": "Владелец отклонил действие или не ответил. Спросите, как поступить иначе."})
        })
    }
    /// Moves one object to the Trash through the engine's checks, with a receipt.
    pub(super) fn trash(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let path = Path::new(field(args, "path"));
        let unlock = args["unlock"] == true;
        let report = folder.join("last.json");
        let home = std::env::home_dir()
            .ok_or_else(|| invalid("Домашняя папка недоступна"))?
            .canonicalize()?;
        let preview = owner::preview(&report, scan, &[path.to_owned()], &home, unlock)?;
        let decision =
            serde_json::to_value(preview.first().ok_or_else(|| invalid("Нет решения"))?)?;
        let Some(token) = decision["token"].as_str() else {
            return Ok(json!({
                "moved": false,
                "locked": decision["locked"],
                "reason": decision["reason"],
                "hint": if decision["locked"] == true {
                    "Объект под замком. Если владелец решил его убрать, повторите вызов с unlock=true."
                } else {
                    "Движок не разрешает перенос этого объекта."
                },
            }));
        };
        let allowed = self.ask(json!({
            "kind": "trash",
            "tool": "trash",
            "detail": path,
            "note": field(args, "reason"),
            "cautions": decision["cautions"],
            "unlock": unlock,
        }))?;
        if !allowed {
            return Ok(json!({"moved": false, "reason": "Владелец не подтвердил перенос."}));
        }
        let outcome =
            serde_json::to_value(owner::recycle(&report, scan, path, &home, unlock, token)?)?;
        // The app reads this journal to hide the row and keep the Finder receipt.
        let mut journal = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.selection.with_extension("moved"))?;
        writeln!(journal, "{}", outcome["moved"][0])?;
        Ok(json!({"moved": true, "receipt": outcome["moved"][0]}))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn desk(dir: &Path, access: &str) -> Desk {
        let file = dir.join("desk.json");
        fs::write(&file, json!({"access": access}).to_string()).unwrap();
        Desk::new("p".into(), file)
    }
    /// Plays the app: answers the next request the way the owner would.
    fn owner_says(dir: &Path, allow: bool) -> thread::JoinHandle<Value> {
        let (ask, answer) = (dir.join("desk.ask"), dir.join("desk.answer"));
        thread::spawn(move || {
            loop {
                if let Ok(raw) = fs::read(&ask)
                    && let Ok(request) = serde_json::from_slice::<Value>(&raw)
                {
                    let reply = json!({"id": request["id"], "allow": allow});
                    fs::write(&answer, reply.to_string()).unwrap();
                    return request;
                }
                thread::sleep(Duration::from_millis(10));
            }
        })
    }

    #[test]
    fn a_command_runs_only_with_the_owners_answer() {
        let tmp = tempfile::tempdir().unwrap();
        let call = json!({"tool_name": "Bash", "input": {"command": "docker volume rm old", "description": "Remove the old volume"}});
        let owner = owner_says(tmp.path(), true);
        let allowed = desk(tmp.path(), "ask").approve(&call).unwrap();
        assert_eq!(allowed["behavior"], "allow");
        assert_eq!(allowed["updatedInput"]["command"], "docker volume rm old");
        let shown = owner.join().unwrap();
        assert_eq!(shown["detail"], "docker volume rm old");
        assert_eq!(shown["kind"], "command");
        assert!(!tmp.path().join("desk.ask").exists() && !tmp.path().join("desk.answer").exists());

        let owner = owner_says(tmp.path(), false);
        assert_eq!(
            desk(tmp.path(), "ask").approve(&call).unwrap()["behavior"],
            "deny"
        );
        owner.join().unwrap();
    }

    #[test]
    fn read_access_denies_without_asking_and_a_stale_answer_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        // An answer left from an earlier request must not approve the next one.
        fs::write(
            tmp.path().join("desk.answer"),
            r#"{"id":"old","allow":true}"#,
        )
        .unwrap();
        let call = json!({"tool_name": "Bash", "input": {"command": "rm -rf x"}});
        let denied = desk(tmp.path(), "read").approve(&call).unwrap();
        assert_eq!(denied["behavior"], "deny");
        assert!(
            denied["message"]
                .as_str()
                .unwrap()
                .contains("только чтение")
        );
        assert!(!tmp.path().join("desk.ask").exists());
    }
}
