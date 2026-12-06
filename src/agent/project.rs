//! A built-in terminal can inspect just its bound project and the current owner selection.
mod hands;
use super::{Snapshot, array, field, invalid, tool};
use crate::disk;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

/// The terminal belongs to a project, not to one inventory: QtClean refreshes the report
/// while a dialog goes on, and every call answers from the report that is on disk now.
pub struct Desk {
    project: String,
    selection: PathBuf,
}

impl Desk {
    pub fn new(project: String, selection: PathBuf) -> Self {
        Self { project, selection }
    }

    fn project<'a>(&self, report: &'a Value) -> io::Result<&'a Value> {
        array(report, "projects")
            .iter()
            .find(|p| p["id"] == self.project)
            .ok_or_else(|| invalid("Проект отсутствует в отчёте"))
    }

    pub(super) fn tools() -> Vec<Value> {
        let id = json!({"type":"string"});
        let page = json!({"offset":{"type":"integer","minimum":0}});
        vec![
            tool(
                "inventory",
                "Saved project links, sizes, duplicate ownership and sessions, 30 per page.",
                page,
                &[],
            ),
            tool(
                "inspect",
                "Evidence and verified neighbours for one linked finding.",
                json!({"id":id}),
                &["id"],
            ),
            tool(
                "contents",
                "List names, dates and file sizes in this project. Start at the root or a linked finding. A relative subdirectory can be inspected next.",
                json!({"id":id,"relative":{"type":"string"},"offset":{"type":"integer","minimum":0}}),
                &[],
            ),
            tool(
                "docker",
                "Check the local Docker engine for live project ownership, mounts and container references.",
                json!({}),
                &[],
            ),
            tool(
                "selection",
                "Read current owner choices, rules and verified cleanup suggestions.",
                json!({}),
                &[],
            ),
            tool(
                "tails",
                "Leftovers outside the project folder: entries of standard per-user locations whose name contains a name the project gives itself. A name match alone does not prove ownership.",
                json!({}),
                &[],
            ),
            tool(
                "prepare_cleanup",
                "On the owner's request, open the native agent review of the owner's current choices. The owner decides which operations to run in QtClean.",
                json!({}),
                &[],
            ),
            tool(
                "trash",
                "Move one file or folder to the Finder Trash through QtClean's checks, with a receipt and a journal entry. Prefer this to rm: it is recoverable. The owner confirms each move in the app. Protected data needs unlock=true, set only when the owner decided to remove that object.",
                json!({"path":{"type":"string","description":"Absolute path"},"reason":{"type":"string","maxLength":300},"unlock":{"type":"boolean"}}),
                &["path", "reason"],
            ),
            tool(
                "approve",
                "Internal: Claude Code routes permission requests here. Do not call it yourself.",
                json!({"tool_name":{"type":"string"},"input":{"type":"object"},"tool_use_id":{"type":"string"}}),
                &["tool_name", "input"],
            ),
            tool(
                "propose_review",
                "Send a note about a linked finding to the owner for review.",
                json!({"id":id,"text":{"type":"string","maxLength":500}}),
                &["id", "text"],
            ),
        ]
    }

    pub(super) fn query(
        &self,
        snap: &Snapshot<'_>,
        name: &str,
        args: &Value,
        folder: &Path,
    ) -> io::Result<Value> {
        let report = snap.report;
        let scan = field(report, "scan_id");
        let p = self.project(report)?;
        let links = array(p, "links");
        let ids: HashSet<_> = links.iter().map(|l| field(l, "finding_id")).collect();
        let row = |id: &str| {
            array(report, "findings")
                .iter()
                .find(|r| r["id"] == id && ids.contains(id))
                .ok_or_else(|| invalid("Объект отсутствует среди подтверждённых связей проекта"))
        };
        let id = field(args, "id");
        let offset = args["offset"].as_u64().unwrap_or(0) as usize;
        let data = match name {
            "inventory" => {
                let rows: Vec<_> = array(report, "findings")
                    .iter()
                    .filter(|f| ids.contains(field(f, "id")))
                    .collect();
                json!({"path":p["path"],"count":rows.len(),"scanned_at":report["scanned_at"],
                    "items":rows.iter().skip(offset).take(30).map(|f|json!({"id":f["id"],"title":f["title"],"bytes":f["bytes"],"rule":f["rule"],"verdict":f["verdict"],"assessment":f["assessment"],
                        "relations":links.iter().filter(|l|l["finding_id"]==f["id"]).map(|l|&l["relation"]).collect::<Vec<_>>(),
                        "owners":owner_names(report,field(f,"id"))})).collect::<Vec<_>>(),
                    "session_count":array(p,"sessions").len(),"sessions":array(p,"sessions").iter().skip(offset).take(30).map(|s|json!({"id":s["id"],"cwd":s["cwd"],"updated_at":s["updated_at"]})).collect::<Vec<_>>()})
            }
            "inspect" => {
                let f = row(id)?;
                let neighbours: Vec<_> = array(f, "related")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|n| row(n).ok())
                    .map(|n| json!({"id":n["id"],"title":n["title"],"rule":n["rule"]}))
                    .collect();
                json!({"title":f["title"],"rule":f["rule"],"path":f["path"],"bytes":f["bytes"],"verdict":f["verdict"],
                    "evidence":f["evidence"],"assessment":f["assessment"],"related":neighbours,"owners":owner_names(report,id)})
            }
            "selection" | "prepare_cleanup" => {
                let mut live: Value =
                    serde_json::from_slice(&disk::small_file(&self.selection, 1024 * 1024)?)?;
                if live["project"] != self.project || live["scan"] != scan {
                    return Err(invalid(
                        "QtClean обновляет данные. Повторите запрос через несколько секунд.",
                    ));
                }
                let key = live.as_object_mut().and_then(|m| m.remove("selectionKey"));
                if name == "selection" {
                    live
                } else {
                    let key = key
                        .and_then(|k| k.as_str().map(str::to_owned))
                        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or_else(|| invalid("Обновите выбор в QtClean"))?;
                    if live["selectedCount"].as_u64().unwrap_or(0) == 0 {
                        return Err(invalid("Сначала выберите объекты проекта в QtClean"));
                    }
                    // The app alone owns this directory and compares the exact selection again.
                    let tmp = self
                        .selection
                        .with_extension(format!("review.{}.tmp", std::process::id()));
                    fs::write(&tmp, key)?;
                    fs::rename(tmp, self.selection.with_extension("review"))?;
                    json!({"state":"review_requested","project":self.project,"selected":live["selectedCount"]})
                }
            }
            "contents" => {
                let root = Path::new(field(p, "path"));
                let base = if id.is_empty() {
                    root
                } else {
                    Path::new(field(row(id)?, "path"))
                };
                let relative = Path::new(field(args, "relative"));
                if relative
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(s) if s != ".git"))
                {
                    return Err(invalid("Укажите подпапку относительно корня проекта"));
                }
                let target = base.join(relative);
                let nested_owner = array(report, "projects").iter().any(|other| {
                    let path = Path::new(field(other, "path"));
                    path != root && path.starts_with(root) && target.starts_with(path)
                });
                if !target.starts_with(root)
                    || nested_owner
                    || !disk::physical(&target)
                    || !target.is_dir()
                {
                    return Err(invalid(
                        "Состав доступен для физической папки внутри проекта",
                    ));
                }
                directory_page(&target, offset)?
            }
            "tails" => {
                let home = std::env::home_dir()
                    .ok_or_else(|| invalid("Домашняя папка недоступна"))?
                    .canonicalize()?;
                let mut found = serde_json::to_value(crate::owner::tails(
                    &folder.join("last.json"),
                    scan,
                    &self.project,
                    &home,
                )?)?;
                // A token confirms a move. Only the app, on the owner's press, may hold one.
                for hit in found["hits"].as_array_mut().into_iter().flatten() {
                    let token = hit.as_object_mut().and_then(|h| h.remove("token"));
                    hit["selectable"] = json!(token.is_some_and(|t| !t.is_null()));
                }
                found
            }
            "docker" => serde_json::to_value(crate::scope::docker_candidates(
                &folder.join("last.json"),
                scan,
                &self.project,
            )?)?,
            "trash" => self.trash(args, scan, folder)?,
            "propose_review" => {
                row(id)?;
                snap.propose(&json!({"scan_id":scan,"notes":[{"id":id,"project_id":self.project,"text":args["text"]}]}),folder)?
            }
            _ => return Err(invalid("Неизвестная операция проекта")),
        };
        Ok(json!({"scan_id":scan,"result":data}))
    }
}

fn owner_names<'a>(report: &'a Value, id: &str) -> Vec<&'a Value> {
    array(report, "projects")
        .iter()
        .filter(|p| array(p, "links").iter().any(|l| l["finding_id"] == id))
        .map(|p| &p["path"])
        .collect()
}

fn directory_page(target: &Path, offset: usize) -> io::Result<Value> {
    let mut entries = fs::read_dir(target)?
        .take(4097)
        .collect::<io::Result<Vec<_>>>()?;
    let limited = entries.len() > 4096;
    entries.truncate(4096);
    entries.sort_by_key(|e| e.file_name());
    let mut items = Vec::new();
    for e in entries.iter().skip(offset).take(40) {
        let meta = fs::symlink_metadata(e.path())?;
        items.push(json!({"name":e.file_name().to_string_lossy(),"kind":if meta.is_symlink() {"link"} else if meta.is_dir() {"directory"} else {"file"},
            "file_bytes":meta.is_file().then_some(meta.len()),
            "modified":meta.modified().ok().and_then(|d|d.duration_since(std::time::UNIX_EPOCH).ok()).map(|d|d.as_secs())}));
    }
    Ok(json!({"entries":items,"count":entries.len(),"limited":limited}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contents_stays_inside_the_owned_physical_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let app = root.join("app");
        let nested = root.join("nested");
        for dir in [&app, &nested] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(app.join("build.lock"), b"x").unwrap();
        let report =
            json!({"scan_id":"s","projects":[{"id":"p","path":root},{"id":"n","path":nested}]});
        let desk = Desk::new("p".into(), root.join("unused"));
        let snap = Snapshot {
            report: &report,
            paths: true,
        };
        let list = |relative| desk.query(&snap, "contents", &json!({"relative":relative}), &root);
        assert_eq!(
            list("app").unwrap()["result"]["entries"][0]["name"],
            "build.lock"
        );
        for foreign in ["nested", "../", "/tmp", ".git"] {
            assert!(list(foreign).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&app, root.join("alias")).unwrap();
            assert!(list("alias").is_err());
        }
    }
    #[test]
    fn private_project_scope_keeps_shared_owners_and_rejects_foreign_evidence() {
        let folder = tempfile::tempdir().unwrap();
        let selection = folder.path().join("desk.json");
        let desk = Desk::new("p".into(), selection.clone());
        let report = json!({"scan_id":"s","projects":[
            {"id":"p","path":"/atlas","links":[{"finding_id":"v","relation":"bind"},{"finding_id":"v","relation":"compose"}]},
            {"id":"other","path":"/other","links":[{"finding_id":"foreign"},{"finding_id":"v"}]}],
            "findings":[{"id":"v","title":"shared volume","related":["foreign"],"action":{"token":"hidden"}},
                {"id":"foreign","title":"other project's data"}]});
        let snapshot = Snapshot {
            report: &report,
            paths: true,
        };
        let query = |tool, args: Value| desk.query(&snapshot, tool, &args, folder.path());
        let page = query("inventory", json!({})).unwrap();
        assert_eq!(page["result"]["count"], 1);
        assert_eq!(
            page["result"]["items"][0]["owners"],
            json!(["/atlas", "/other"])
        );
        assert_eq!(
            query("inspect", json!({"id":"v"})).unwrap()["result"]["related"],
            json!([])
        );
        assert!(!page.to_string().contains("hidden"));
        for tool in [
            "inspect",
            "contents",
            "propose_review",
            "projects",
            "remove",
            "session",
        ] {
            assert!(query(tool, json!({"id":"foreign","text":"wrong"})).is_err());
        }
        assert!(
            query("inventory", json!({"offset":1})).unwrap()["result"]["items"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        fs::write(&selection, br#"{"project":"other","scan":"s"}"#).unwrap();
        assert!(query("selection", json!({})).is_err());
        fs::write(
            &selection,
            br#"{"project":"p","scan":"s","selectedCount":1}"#,
        )
        .unwrap();
        assert_eq!(
            query("selection", json!({})).unwrap()["result"]["selectedCount"],
            1
        );
        // QtClean refreshed the report while the dialog goes on. The same terminal answers
        // from the new report, and a selection written for the old one waits to be rewritten.
        let mut newer = report.clone();
        newer["scan_id"] = json!("s2");
        let snapshot = Snapshot {
            report: &newer,
            paths: true,
        };
        let page = desk
            .query(&snapshot, "inventory", &json!({}), folder.path())
            .unwrap();
        assert_eq!(
            (&page["scan_id"], &page["result"]["count"]),
            (&json!("s2"), &json!(1))
        );
        assert!(
            desk.query(&snapshot, "selection", &json!({}), folder.path())
                .is_err()
        );
    }
}
