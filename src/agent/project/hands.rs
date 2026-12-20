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
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// The owner may be away from the screen for a while.
const PATIENCE: Duration = Duration::from_secs(900);

/// The kind of request only the owner in person may allow: the removal of the whole project.
/// A request marked `in_person` is allowed so as well. An answer given on a standing
/// permission does not name the kind it answers, and an answer that does not name the kind of
/// such a request allows nothing.
const IN_PERSON: &str = "retire";

/// What became of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Said {
    Yes,
    No,
    /// Allowed by the app on a standing permission, although only the owner in person may
    /// allow it: the owner never saw it.
    Unseen,
}

#[derive(Deserialize)]
struct Answer {
    id: String,
    allow: bool,
    /// The kind of the request the owner saw, as the app repeats it.
    kind: Option<String>,
}

impl Desk {
    /// `read` keeps the agent to inspection, `ask` routes every change to the owner and
    /// `full` is the owner's standing permission. The app answers in both of the latter.
    pub(super) fn reads_only(&self) -> io::Result<bool> {
        let desk: Value = serde_json::from_slice(&disk::small_file(&self.selection, 1024 * 1024)?)?;
        Ok(desk["access"] == "read")
    }
    /// Shows one request to the owner and waits for the answer.
    pub(super) fn ask(&self, request: Value) -> io::Result<bool> {
        Ok(self.decide(request)? == Said::Yes)
    }
    /// `ask`, telling a refusal from an answer the owner never saw: one that allows a request
    /// only the owner in person may allow, given on a standing permission.
    pub(super) fn decide(&self, mut request: Value) -> io::Result<Said> {
        if self.reads_only()? {
            return Ok(Said::No);
        }
        let seed = (
            std::process::id(),
            now(),
            Instant::now().elapsed().as_nanos(),
            &request,
        );
        let id = digest(&serde_json::to_vec(&seed)?)[..16].to_owned();
        request["id"] = json!(id);
        let in_person = request["kind"] == IN_PERSON || request["in_person"] == true;
        let kind = request["kind"].as_str().unwrap_or_default().to_owned();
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
                let seen = !in_person || reply.kind.as_deref() == Some(kind.as_str());
                break match (reply.allow, seen) {
                    (true, true) => Said::Yes,
                    (true, false) => Said::Unseen,
                    (false, _) => Said::No,
                };
            }
            // A closed terminal takes its desk away: nobody is left to answer.
            if Instant::now() >= deadline || !self.selection.exists() {
                break Said::No;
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
    /// Moves the named objects to the Trash through the engine's checks. The owner sees the
    /// whole list once, with a mark on every protected object. What the engine refuses is
    /// reported back and never shown as a choice.
    pub(super) fn trash(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let mut paths: Vec<PathBuf> = Vec::new();
        // One object may still be named the earlier way. A path named twice is one object.
        let named = args["paths"].as_array().into_iter().flatten();
        for path in named.chain(args.get("path")).filter_map(Value::as_str) {
            if !paths.iter().any(|known| known == Path::new(path)) {
                paths.push(path.into());
            }
        }
        if paths.is_empty() || paths.len() > 30 {
            return Err(invalid("Назовите от 1 до 30 путей в paths"));
        }
        let report = folder.join("last.json");
        let home = std::env::home_dir()
            .ok_or_else(|| invalid("Домашняя папка недоступна"))?
            .canonicalize()?;
        let decide = |paths: &[PathBuf], unlock: bool| -> io::Result<Vec<Value>> {
            let decisions =
                serde_json::to_value(owner::preview(&report, scan, paths, &home, unlock)?)?;
            Ok(decisions.as_array().cloned().unwrap_or_default())
        };
        // The owner's word on protected data lifts the lock only where the engine holds one:
        // every other object is decided as if the word had not been said.
        let mut decisions = decide(&paths, false)?;
        if args["unlock"] == true {
            for (path, decision) in paths.iter().zip(decisions.iter_mut()) {
                if decision["token"].is_null() && decision["locked"] == true {
                    *decision = decide(std::slice::from_ref(path), true)?
                        .pop()
                        .ok_or_else(|| invalid("Нет решения"))?;
                    decision["unlocked"] = json!(true);
                }
            }
        }
        let mut results = Vec::new();
        let mut ready = Vec::new();
        for (path, decision) in paths.iter().zip(&decisions) {
            match decision["token"].as_str() {
                Some(token) => ready.push((path, token, decision["unlocked"] == true, &decision["cautions"])),
                None => results.push(json!({
                    "path": path,
                    "moved": false,
                    "locked": decision["locked"],
                    "reason": decision["reason"],
                    "hint": if decision["locked"] == true {
                        "Объект под замком. Если владелец решил его убрать, повторите вызов для него с unlock=true."
                    } else {
                        "Движок не разрешает перенос этого объекта."
                    },
                })),
            }
        }
        if ready.is_empty() {
            return Ok(json!({"results": results}));
        }
        let locked = ready.iter().filter(|row| row.2).count();
        let mut listed = vec![format!("Объектов: {}, под замком: {locked}", ready.len())];
        listed.extend(ready.iter().map(|(path, _, unlocked, _)| {
            format!(
                "{}{}",
                if *unlocked {
                    "[под замком] "
                } else {
                    ""
                },
                path.display()
            )
        }));
        let items: Vec<_> = ready
            .iter()
            .map(|(path, _, unlocked, cautions)| json!({"path": path, "locked": unlocked, "cautions": cautions}))
            .collect();
        let cautions: Vec<_> = ready
            .iter()
            .flat_map(|row| row.3.as_array().into_iter().flatten().cloned())
            .collect();
        let allowed = self.ask(json!({
            "kind": "trash",
            "tool": "trash",
            "detail": listed.join("\n"),
            "items": items,
            "note": field(args, "reason"),
            "cautions": cautions,
            "unlock": locked > 0,
        }))?;
        // The app reads this journal to hide the rows and keep the Finder receipts. A move
        // that happened is reported even when the journal could not be written.
        let mut journal = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.selection.with_extension("moved"))
            .ok();
        for (path, token, unlocked, _) in ready {
            if !allowed {
                results.push(json!({"path": path, "moved": false,
                    "reason": "Владелец не подтвердил перенос."}));
                continue;
            }
            // One object that changed meanwhile does not stop the rest of the list.
            results.push(
                match owner::recycle(&report, scan, path, &home, unlocked, token)
                    .and_then(|outcome| Ok(serde_json::to_value(outcome)?))
                {
                    Ok(outcome) => {
                        if let Some(journal) = &mut journal {
                            let _ = writeln!(journal, "{}", outcome["moved"][0]);
                        }
                        json!({"path": path, "moved": true, "receipt": outcome["moved"][0]})
                    }
                    Err(error) => {
                        json!({"path": path, "moved": false, "reason": error.to_string()})
                    }
                },
            );
        }
        Ok(json!({"results": results}))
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
        app_answers(dir, json!({"allow": allow}))
    }
    /// Plays the app: gives this answer to the next request, with the id of the request.
    fn app_answers(dir: &Path, mut reply: Value) -> thread::JoinHandle<Value> {
        let (ask, answer) = (dir.join("desk.ask"), dir.join("desk.answer"));
        thread::spawn(move || {
            loop {
                if let Ok(raw) = fs::read(&ask)
                    && let Ok(request) = serde_json::from_slice::<Value>(&raw)
                {
                    reply["id"] = request["id"].clone();
                    fs::write(&answer, reply.to_string()).unwrap();
                    return request;
                }
                thread::sleep(Duration::from_millis(10));
            }
        })
    }

    #[test]
    fn the_whole_project_goes_only_on_an_answer_that_names_that_request() {
        let tmp = tempfile::tempdir().unwrap();
        // Under the standing permission too: that is where an answer comes without a look.
        let desk = desk(tmp.path(), "full");
        let request = || json!({"kind": "retire", "tool": "retire", "detail": "the plan"});
        let standing = owner_says(tmp.path(), true);
        assert!(!desk.ask(request()).unwrap());
        assert_eq!(standing.join().unwrap()["kind"], "retire");
        let other = app_answers(tmp.path(), json!({"allow": true, "kind": "command"}));
        assert!(!desk.ask(request()).unwrap());
        other.join().unwrap();
        let refused = app_answers(tmp.path(), json!({"allow": false, "kind": "retire"}));
        assert!(!desk.ask(request()).unwrap());
        refused.join().unwrap();
        let in_person = app_answers(tmp.path(), json!({"allow": true, "kind": "retire"}));
        assert!(desk.ask(request()).unwrap());
        in_person.join().unwrap();
        // Any other request is answered as before.
        let standing = owner_says(tmp.path(), true);
        assert!(desk.ask(json!({"kind": "trash", "detail": "x"})).unwrap());
        standing.join().unwrap();
        // A plan that lifts a lock waits for the owner in person too, by its own kind.
        let lifting = || json!({"kind": "trim", "tool": "trim", "in_person": true});
        let standing = owner_says(tmp.path(), true);
        assert_eq!(desk.decide(lifting()).unwrap(), Said::Unseen);
        assert_eq!(standing.join().unwrap()["in_person"], true);
        let refused = owner_says(tmp.path(), false);
        assert_eq!(desk.decide(lifting()).unwrap(), Said::No);
        refused.join().unwrap();
        let retire = app_answers(tmp.path(), json!({"allow": true, "kind": "retire"}));
        assert!(!desk.ask(lifting()).unwrap());
        retire.join().unwrap();
        let in_person = app_answers(tmp.path(), json!({"allow": true, "kind": "trim"}));
        assert!(desk.ask(lifting()).unwrap());
        in_person.join().unwrap();
        let standing = owner_says(tmp.path(), true);
        assert!(
            desk.ask(json!({"kind": "trim", "in_person": false}))
                .unwrap()
        );
        standing.join().unwrap();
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
