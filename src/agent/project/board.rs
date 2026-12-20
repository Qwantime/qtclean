//! The project as the owner's board shows it, and the agent's ways to act on it: the survey as
//! text, the engine's plan for a set of its rows carried out on one confirmation of the owner,
//! a proposal the board shows as ticks, and the written steps of the ready-made commands.
//! Rows are named by the short ids of the survey; the engine resolves them, and an id that
//! names no row, or several, is refused.
use super::{Desk, hands::Said};
use crate::{
    agent::{array, field, invalid, plain},
    disk,
    model::now,
    trim::{self, Choice, Request},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The ready-made commands, each a file `playbooks/<name>.md` beside the agent's guide.
pub(super) const PLAYBOOKS: [&str; 6] = [
    "squeeze",
    "code-only",
    "worktrees",
    "history",
    "backups",
    "deep",
];
/// A proposal names at most this many rows of each kind.
const PROPOSED: usize = 200;
/// The app answered for the owner a plan that only the owner in person may confirm.
const UNSEEN: &str = "План снимает замок, делает снимок, режет историю или содержит больше 30 шагов: \
                      его подтверждает только владелец лично, а приложение ответило за него. \
                      Попросите владельца обновить QtClean или убрать эти строки на доске. Ничего \
                      не изменено.";

fn home() -> io::Result<PathBuf> {
    std::env::home_dir()
        .ok_or_else(|| invalid("Домашняя папка недоступна"))?
        .canonicalize()
}
/// The ids the agent named under `key`.
fn ids(args: &Value, key: &str) -> io::Result<Vec<String>> {
    let named = array(args, key).iter().map(|id| {
        let id = id.as_str().filter(|id| !id.trim().is_empty());
        id.map(|id| id.trim().to_owned())
            .ok_or_else(|| invalid("Строки называются их id из survey"))
    });
    named.collect()
}

impl Desk {
    /// What a request about this project names: the report on disk now, and the folder the
    /// archive keeps its settings in.
    fn request<'a>(
        &'a self,
        report: &'a Path,
        scan: &'a str,
        folder: &'a Path,
        home: &'a Path,
    ) -> Request<'a> {
        Request {
            report,
            scan,
            project: &self.project,
            config: folder,
            home,
        }
    }

    /// The ids of the board's rows now; none when the project could not be looked at.
    pub(super) fn board(&self, scan: &str, folder: &Path) -> Vec<String> {
        let (Ok(home), report) = (home(), folder.join("last.json")) else {
            return vec![];
        };
        trim::ids(&self.request(&report, scan, folder, &home)).unwrap_or_default()
    }

    pub(super) fn survey(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let (home, report) = (home()?, folder.join("last.json"));
        let request = self.request(&report, scan, folder, &home);
        let inside = ids(args, "inside")?;
        let text = match inside.is_empty() {
            true => trim::brief(&request, args["tails"] == true)?,
            false => trim::brief_inside(&request, &inside)?,
        };
        Ok(json!(text))
    }

    /// The plan for the rows, or with `apply` the plan carried out after the owner confirmed
    /// it. The owner is asked once; a plan that lifts a lock, takes a snapshot or cuts the
    /// history waits for the owner in person in every access mode.
    pub(super) fn trim(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let apply = args["apply"] == true;
        if apply && self.reads_only()? {
            return Err(invalid(
                "Владелец открыл агенту только чтение. Чтобы убрать строки разбора, он меняет доступ в меню агента QtClean.",
            ));
        }
        let (home, report) = (home()?, folder.join("last.json"));
        let request = self.request(&report, scan, folder, &home);
        let mut choice = Choice {
            cut: ids(args, "cut")?,
            unlock: ids(args, "unlock")?,
            snapshot: args["snapshot"] == true,
            inside: ids(args, "inside")?,
        };
        if let Some(name) = args.get("preset").and_then(Value::as_str) {
            // Only `code` takes leftovers outside the folder.
            let survey = trim::survey(&request, name == "code")?;
            let preset = survey
                .preset(name)
                .ok_or_else(|| invalid("Готовый выбор называется squeeze или code"))?;
            choice.cut.extend(preset.iter().cloned());
        }
        if choice.cut.is_empty() {
            return Err(invalid(
                "Назовите строки разбора в cut или готовый выбор в preset",
            ));
        }
        let plan = trim::plan(&request, &choice)?;
        let mut shown = serde_json::to_value(&plan)?;
        // The token is the owner's confirmation. It never leaves the engine.
        if let Some(fields) = shown.as_object_mut() {
            fields.remove("token");
        }
        shown["ready"] = json!(plan.token().is_some());
        if !apply {
            return Ok(shown);
        }
        let Some(token) = plan.token() else {
            let reason = match array(&shown, "blockers").is_empty() {
                true => "В плане нечего убирать: всё выбранное остаётся по причинам из stays.",
                false => {
                    "Плану мешают причины из blockers. Назовите их владельцу вместе с тем, что их снимет."
                }
            };
            return Ok(json!({"done": false, "blockers": shown["blockers"],
                "stays": shown["stays"], "reason": reason}));
        };
        // The steps that lift a lock come first: they are what the owner decides on.
        let lifted = plan.lifted();
        let steps = array(&shown, "steps").iter().zip(lifted);
        let mut items: Vec<Value> = steps
            .map(|(step, locked)| {
                let mut item = step.clone();
                item["locked"] = json!(locked);
                item
            })
            .collect();
        items.sort_by_key(|item| item["locked"] != true);
        // Who may confirm is decided by what the token seals: the plan carried out says the
        // same as the plan shown.
        let said = self.decide(json!({
            "kind": "trim",
            "tool": "trim",
            "detail": plan.describe(),
            "items": items,
            "stays": shown["stays"],
            "note": field(args, "reason"),
            "cautions": shown["cautions"],
            "unlock": lifted.iter().any(|locked| *locked),
            "in_person": plan.in_person(),
        }))?;
        match said {
            Said::Yes => {}
            Said::No => {
                return Ok(json!({"done": false,
                    "reason": "Владелец не подтвердил план. Ничего не изменено."}));
            }
            Said::Unseen => return Ok(json!({"done": false, "reason": UNSEEN})),
        }
        let receipt = trim::apply(&request, &choice, token, &mut io::sink())?;
        let receipt = serde_json::to_value(receipt)?;
        // The app reads this journal to hide the rows and keep the Finder receipts. A move
        // that happened is reported even when the journal could not be written.
        let mut journal = fs::OpenOptions::new();
        let journal = journal.create(true).append(true);
        if let Ok(mut journal) = journal.open(self.selection.with_extension("moved")) {
            for transfer in array(&receipt, "moved") {
                let _ = writeln!(journal, "{transfer}");
            }
        }
        Ok(receipt)
    }

    /// Writes the agent's decision on rows of the survey beside the desk, for the board. A
    /// locked row may be proposed: the board shows it as a suggestion to open and never opens
    /// it by itself. A held row cannot go and is refused.
    pub(super) fn propose(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let (home, report) = (home()?, folder.join("last.json"));
        let request = self.request(&report, scan, folder, &home);
        let (cut, leave) = (array(args, "cut"), array(args, "leave"));
        if cut.len() + leave.len() == 0 || cut.len() > PROPOSED || leave.len() > PROPOSED {
            return Err(invalid(&format!(
                "Назовите от 1 до {PROPOSED} строк в cut и в leave"
            )));
        }
        let note = field(args, "note");
        if note.chars().count() > 500 {
            return Err(invalid("Заметка длиннее 500 знаков"));
        }
        // Every row is named as `trim` names it: also children of unfolded folders and rows
        // the board does not list.
        let mut named = Vec::new();
        for entry in cut.iter().chain(leave) {
            let reason = field(entry, "reason").trim();
            if reason.is_empty() || reason.chars().count() > 300 {
                return Err(invalid("У каждой строки должна быть причина до 300 знаков"));
            }
            named.push(field(entry, "id").trim().to_owned());
        }
        let rows = trim::named(&request, &ids(args, "inside")?, &named)?;
        let mut seen = HashSet::new();
        let mut rows = rows.into_iter();
        let mut entries = |listed: &[Value], cut: bool| -> io::Result<Vec<Value>> {
            let mut entries = Vec::new();
            for (entry, (id, state)) in listed.iter().zip(rows.by_ref()) {
                let short = crate::projects::prompt::short(&id).to_owned();
                if !seen.insert(id.clone()) {
                    return Err(invalid(&format!("Строка {short} названа дважды")));
                }
                if cut && state == "held" {
                    return Err(invalid(&format!(
                        "Строку {short} сейчас убрать нельзя: её состояние held. Оставьте её в leave или не называйте."
                    )));
                }
                let reason = plain(field(entry, "reason").trim(), 300);
                let mut entry = json!({"id": id, "reason": reason});
                if cut {
                    entry["state"] = json!(state);
                }
                entries.push(entry);
            }
            Ok(entries)
        };
        let cut = entries(cut, true)?;
        let leave = entries(leave, false)?;
        let proposal = json!({
            "schema": 1,
            "project": self.project,
            "scan": scan,
            "at": now(),
            "cut": cut,
            "leave": leave,
            "note": (!note.trim().is_empty()).then(|| plain(note.trim(), 500)),
        });
        // One proposal per dialog: the newer one takes the place of the older at once.
        let file = self.selection.with_extension("proposal");
        let draft = self.selection.with_extension("proposal.tmp");
        fs::write(&draft, serde_json::to_vec(&proposal)?)?;
        fs::rename(draft, file)?;
        Ok(json!({"cut": cut.len(), "leave": leave.len(),
            "board": "Предложение показано на доске проекта: владелец решает там."}))
    }

    /// The written steps of one ready-made command.
    pub(super) fn playbook(&self, args: &Value) -> io::Result<Value> {
        let name = field(args, "name");
        if !PLAYBOOKS.contains(&name) {
            return Err(invalid(&format!(
                "Готовой команды «{}» нет. Есть: {}.",
                plain(name, 40),
                PLAYBOOKS.join(", ")
            )));
        }
        let guide = self.guide.as_deref().ok_or_else(|| {
            invalid("Агент запущен без справочника: готовые команды лежат рядом с ним.")
        })?;
        let file = guide
            .parent()
            .unwrap_or(Path::new("."))
            .join("playbooks")
            .join(format!("{name}.md"));
        let text = disk::small_file(&file, 64 * 1024).map_err(|e| {
            invalid(&format!(
                "Нет файла готовой команды {}: {e}",
                file.display()
            ))
        })?;
        Ok(json!(String::from_utf8_lossy(&text)))
    }
}
