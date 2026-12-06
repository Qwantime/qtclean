//! Parting with the whole project. The agent reads the engine's plan and may ask for it to be
//! carried out. The owner confirms exactly that plan, once, in every access mode: the app
//! tells this request from the others by its kind.
use super::Desk;
use crate::{
    agent::{array, field, invalid},
    whole::{self, Request},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

impl Desk {
    pub(super) fn retire(&self, args: &Value, scan: &str, folder: &Path) -> io::Result<Value> {
        let apply = args["apply"] == true;
        if apply && self.reads_only()? {
            return Err(invalid(
                "Владелец открыл агенту только чтение. Чтобы убрать проект, он меняет доступ в меню агента QtClean.",
            ));
        }
        let home = std::env::home_dir()
            .ok_or_else(|| invalid("Домашняя папка недоступна"))?
            .canonicalize()?;
        let report = folder.join("last.json");
        let request = Request {
            report: &report,
            scan,
            project: &self.project,
            // The archive keeps its settings in the folder the reports are in.
            config: folder,
            home: &home,
        };
        let plan = whole::plan(&request)?;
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
            return Ok(json!({"done": false, "blockers": shown["blockers"],
                "reason": "Удалению мешают причины из blockers. Назовите их владельцу вместе с тем, что их снимет."}));
        };
        let cautions: Vec<String> = plan.git_warning().into_iter().collect();
        let allowed = self.ask(json!({
            "kind": "retire",
            "tool": "retire",
            "detail": plan.describe(),
            "items": shown["steps"],
            "stays": shown["stays"],
            "note": field(args, "reason"),
            "cautions": cautions,
        }))?;
        if !allowed {
            return Ok(json!({"done": false,
                "reason": "Владелец не подтвердил удаление проекта. Ничего не изменено."}));
        }
        let receipt = whole::remove(&request, token, &mut io::sink())?;
        let mut receipt = serde_json::to_value(receipt)?;
        // The app reads this journal to hide the rows and keep the Finder receipts. A move
        // that happened is reported even when the journal could not be written.
        let mut journal = fs::OpenOptions::new();
        let journal = journal.create(true).append(true);
        if let Ok(mut journal) = journal.open(self.selection.with_extension("moved")) {
            for transfer in array(&receipt, "moved") {
                let _ = writeln!(journal, "{transfer}");
            }
        }
        receipt["done"] = json!(receipt["stopped"].is_null());
        Ok(receipt)
    }
}
