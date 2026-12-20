//! A built-in terminal can inspect just its bound project and the current owner selection.
mod board;
pub(crate) mod brief;
mod hands;
mod retire;
mod scout;
use super::{Snapshot, array, field, invalid, tool};
use crate::{disk, projects::prompt::short};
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
    /// The guide the agent was started with. The ready-made commands lie beside it.
    guide: Option<PathBuf>,
}

impl Desk {
    pub fn new(project: String, selection: PathBuf) -> Self {
        Self {
            project,
            selection,
            guide: None,
        }
    }
    /// The same desk for an agent started with this guide.
    pub fn guided(self, guide: Option<PathBuf>) -> Self {
        Self { guide, ..self }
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
                "All project links beyond the brief: sizes, verdicts, other owners, sessions. 30 per page.",
                page,
                &[],
            ),
            tool(
                "inspect",
                "Evidence, path, owners and verified neighbours of links, by the short ids from the brief. Pass every id you need in one call.",
                json!({"ids":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":12},"id":id}),
                &[],
            ),
            tool(
                "contents",
                "Children of a project folder with measured sizes, largest first, and whether QtClean lets each be moved. Use instead of du and ls. Start at the project root, a link id, or a path relative to either.",
                json!({"id":id,"relative":{"type":"string"},"offset":{"type":"integer","minimum":0}}),
                &[],
            ),
            tool(
                "find",
                "Search inside the project, largest first. Use instead of find. name: part of a file name; kind dir finds whole folders by name and measures them.",
                json!({"name":{"type":"string"},"min_mb":{"type":"number","minimum":0},"older_days":{"type":"integer","minimum":0},"kind":{"type":"string","enum":["file","dir"]},"relative":{"type":"string"}}),
                &[],
            ),
            tool(
                "holders",
                "Processes that keep files open under a path of the project. Call it when QtClean says an object is in use by a process. relative: path from the project root, empty for the whole project.",
                json!({"relative":{"type":"string"}}),
                &[],
            ),
            tool(
                "git",
                "Fresh repository state: branch, changed and untracked files, commits that exist only on this Mac, stashes, working copies, remotes.",
                json!({}),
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
                "Move files or folders to the Finder Trash through QtClean's checks, with receipts. Recoverable, so prefer it to rm. Pass everything that belongs to one decision in one call: the owner confirms the call once. Protected data needs unlock=true, set only when the owner decided to remove it.",
                json!({"paths":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":30,"description":"Absolute paths"},"reason":{"type":"string","maxLength":300},"unlock":{"type":"boolean"}}),
                &["paths", "reason"],
            ),
            tool(
                "retire",
                "Remove the whole project with everything that belongs to it. Without arguments it returns the engine's plan and what blocks it; with apply=true the owner confirms that plan once, the engine snapshots the folder and the Docker volumes into the archive, removes the rest and returns the receipt.",
                json!({"apply":{"type":"boolean"},"reason":{"type":"string","maxLength":300}}),
                &[],
            ),
            tool(
                "survey",
                "The project as the owner's board shows it: groups of rows, each with a short id, size, state (free: may go; locked: only on the owner's word on that very row; held: not now, with the reason), kind and place, and the two presets. Read-only. tails also looks for leftovers outside the folder; inside lists the children of folder rows, unfolded in turn.",
                json!({"tails":{"type":"boolean"},"inside":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":8}}),
                &[],
            ),
            tool(
                "trim",
                "Cut rows of the survey with the engine's checks. Without apply it returns the engine's plan: the steps in order, what stays and why, what blocks it. With apply=true QtClean puts that plan to the owner once as the access setting says, the engine carries it out and returns the receipt. A plan that unlocks rows, takes a snapshot, cuts the history or has more than 30 steps is always confirmed by the owner in person. preset and cut add up. unlock: only locked rows the owner named in this dialog, also listed in cut. inside: folder rows unfolded first, so that their children can be cut. snapshot saves the project into the archive first. Ids are the survey's, not the brief's finding ids.",
                json!({"cut":{"type":"array","items":{"type":"string"},"maxItems":500},"preset":{"type":"string","enum":["squeeze","code"]},"unlock":{"type":"array","items":{"type":"string"},"maxItems":500},"inside":{"type":"array","items":{"type":"string"},"maxItems":8},"snapshot":{"type":"boolean"},"apply":{"type":"boolean"},"reason":{"type":"string","maxLength":300}}),
                &[],
            ),
            tool(
                "propose",
                "Send your decision on rows of the survey to the owner's board: rows to cut and rows to leave, each with a reason. Changes nothing on disk: the owner sees them as ticks and decides there. A new proposal replaces the previous one. inside: folder rows unfolded first, so that their children can be named.",
                json!({"inside":{"type":"array","items":{"type":"string"},"maxItems":8},"cut":{"type":"array","maxItems":200,"items":{"type":"object","properties":{"id":id,"reason":{"type":"string","maxLength":300}},"required":["id","reason"],"additionalProperties":false}},"leave":{"type":"array","maxItems":200,"items":{"type":"object","properties":{"id":id,"reason":{"type":"string","maxLength":300}},"required":["id","reason"],"additionalProperties":false}},"note":{"type":"string","maxLength":500}}),
                &["cut"],
            ),
            tool(
                "playbook",
                "The written steps of a ready-made command. Call it first when the owner asks for one, and follow it.",
                json!({"name":{"type":"string","enum":board::PLAYBOOKS}}),
                &["name"],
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
        // The brief shows the first characters of an id. They name one link of this project.
        let row = |id: &str| {
            let mut named = array(report, "findings").iter().filter(|r| {
                let whole = field(r, "id");
                ids.contains(whole) && (whole == id || id.len() >= 4 && whole.starts_with(id))
            });
            match (named.next(), named.next()) {
                (Some(one), None) => Ok(one),
                (Some(_), Some(_)) => Err(invalid("Таких связей несколько. Укажите id полнее")),
                _ => Err(invalid(MISSING)),
            }
        };
        // Rows of the board are named by ids of the same look: one of them is told as such.
        let board = std::cell::OnceCell::new();
        let named = |id: &str| {
            row(id).map_err(|missing| {
                // Only an id written the way the board writes its own is worth that look.
                if missing.to_string() != MISSING || crate::trim::well_formed(id).is_err() {
                    return missing;
                }
                let board = board.get_or_init(|| self.board(scan, folder));
                match crate::trim::matching(board.iter().map(String::as_str), id) {
                    Ok(Some(_)) => invalid(&format!(
                        "Это id строки доски, а {name} принимает id находки из сводки диалога."
                    )),
                    _ => missing,
                }
            })
        };
        let root = Path::new(field(p, "path"));
        // A folder the agent may look into: inside this project, outside its Git internals
        // and outside a project nested in it.
        let folder_in = |base: &Path| -> io::Result<PathBuf> {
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
            // A root the inventory does not offer is another repository's all the same.
            let unlisted = array(report, "unlisted").iter().filter_map(Value::as_str);
            let nested_owner = nested_owner
                || unlisted
                    .map(Path::new)
                    .any(|path| path.starts_with(root) && target.starts_with(path));
            if !target.starts_with(root)
                || nested_owner
                || !disk::physical(&target)
                || !target.is_dir()
            {
                return Err(invalid(
                    "Состав доступен для физической папки внутри проекта",
                ));
            }
            Ok(target)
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
                    "items":rows.iter().skip(offset).take(30).map(|f|json!({"id":short(field(f,"id")),"title":f["title"],"path":f["path"],"bytes":f["bytes"],"rule":f["rule"],"verdict":f["verdict"],"assessment":f["assessment"],
                        "relations":links.iter().filter(|l|l["finding_id"]==f["id"]).map(|l|&l["relation"]).collect::<Vec<_>>(),
                        "owners":owner_names(report,field(f,"id"))})).collect::<Vec<_>>(),
                    "session_count":array(p,"sessions").len(),"sessions":array(p,"sessions").iter().skip(offset).take(30).map(|s|json!({"id":s["id"],"cwd":s["cwd"],"updated_at":s["updated_at"]})).collect::<Vec<_>>()})
            }
            "inspect" => {
                let described = |f: &Value| {
                    let neighbours: Vec<_> = array(f, "related")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|n| row(n).ok())
                    .map(|n| json!({"id":short(field(n,"id")),"title":n["title"],"rule":n["rule"]}))
                    .collect();
                    // The owners are looked up by the whole id: the agent may have typed a part.
                    json!({"id":short(field(f,"id")),"title":f["title"],"rule":f["rule"],"path":f["path"],"bytes":f["bytes"],"verdict":f["verdict"],
                    "evidence":f["evidence"],"assessment":f["assessment"],"related":neighbours,"owners":owner_names(report,field(f,"id"))})
                };
                // Several links cost one turn instead of one each. An id that names no link
                // of this project is answered in its place and does not fail the rest.
                match args["ids"].as_array() {
                    Some(ids) if !ids.is_empty() => json!({"items": ids.iter().take(12).map(|id| {
                        let id = id.as_str().unwrap_or_default();
                        named(id).map_or_else(|e| json!({"id": id, "error": e.to_string()}), described)
                    }).collect::<Vec<_>>()}),
                    _ => described(named(id)?),
                }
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
                let base = if id.is_empty() {
                    root
                } else {
                    Path::new(field(named(id)?, "path"))
                };
                let target = folder_in(base)?;
                measured_page(&folder.join("last.json"), scan, &target, offset)
                    .or_else(|_| directory_page(&target, offset))?
            }
            "find" => scout::find(root, &folder_in(root)?, args)?,
            "git" => scout::git(root),
            "holders" => {
                // A file or a folder of this project, named from its root.
                let relative = Path::new(field(args, "relative"));
                if relative
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
                {
                    return Err(invalid("Укажите путь относительно корня проекта"));
                }
                let processes: Vec<_> = crate::host::holders(&root.join(relative))?
                    .into_iter()
                    .map(|(pid, command)| json!({"pid": pid, "command": command}))
                    .collect();
                json!({"processes": processes})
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
            "retire" => self.retire(args, scan, folder)?,
            "survey" => self.survey(args, scan, folder)?,
            "trim" => self.trim(args, scan, folder)?,
            "propose" => self.propose(args, scan, folder)?,
            "playbook" => self.playbook(args)?,
            "propose_review" => {
                let whole = &named(id)?["id"];
                snap.propose(&json!({"scan_id":scan,"notes":[{"id":whole,"project_id":self.project,"text":args["text"]}]}),folder)?
            }
            _ => return Err(invalid("Неизвестная операция проекта")),
        };
        Ok(json!({"scan_id":scan,"result":data}))
    }
}

/// An id the agent typed names no finding linked to this project.
const MISSING: &str = "Объект отсутствует среди подтверждённых связей проекта";

fn owner_names<'a>(report: &'a Value, id: &str) -> Vec<&'a Value> {
    array(report, "projects")
        .iter()
        .filter(|p| array(p, "links").iter().any(|l| l["finding_id"] == id))
        .map(|p| &p["path"])
        .collect()
}

/// A folder as the app unfolds it: every child measured, largest first, with the engine's
/// answer whether it may be moved. The token that confirms a move stays with the app.
fn measured_page(report: &Path, scan: &str, target: &Path, offset: usize) -> io::Result<Value> {
    let home = std::env::home_dir()
        .ok_or_else(|| invalid("Домашняя папка недоступна"))?
        .canonicalize()?;
    let listing = serde_json::to_value(crate::owner::contents(report, scan, target, &home)?)?;
    let entries = array(&listing, "entries");
    let items: Vec<_> = entries
        .iter()
        .skip(offset)
        .take(40)
        .map(|e| {
            let mut item = json!({"name":e["name"],"kind":e["kind"],"bytes":e["bytes"],
                "modified":e["modified"],"movable":!e["token"].is_null()});
            for key in ["locked", "reason", "partial"] {
                if e[key] == true || e[key].is_string() {
                    item[key] = e[key].clone();
                }
            }
            if !array(e, "cautions").is_empty() {
                item["cautions"] = e["cautions"].clone();
            }
            item
        })
        .collect();
    Ok(json!({"entries":items,"count":entries.len(),"limited":listing["limited"]}))
}

/// Names only, for a folder outside the inventoried area of the project.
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
        // A repository the inventory does not offer is another project's all the same.
        let legacy = root.join("Backups/legacy");
        for dir in [&app, &nested, &legacy] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(app.join("build.lock"), b"x").unwrap();
        let report = json!({"scan_id":"s","projects":[{"id":"p","path":root},{"id":"n","path":nested}],
            "unlisted": [legacy]});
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
        for foreign in ["nested", "Backups/legacy", "../", "/tmp", ".git"] {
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
