#[cfg(unix)]
pub mod files;
pub mod history;
pub(crate) mod libraries;
pub mod owner;
pub(crate) mod prompt;
pub mod records;
pub mod retire;
pub mod scope;
pub(crate) mod sessions;
mod sheet;
pub mod tails;
pub mod trim;
pub mod vault;
pub mod whole;
use crate::{
    disk,
    host::command,
    model::{Finding, Group, Project, Session, Verdict},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Index {
    // Every checkout resolves to its primary project. The deepest checkout wins.
    directories: BTreeMap<PathBuf, PathBuf>,
    projects: BTreeMap<PathBuf, Project>,
}
impl Index {
    pub fn register(&mut self, checkout: &Path, primary: &Path) {
        self.directories.insert(checkout.into(), primary.into());
        self.project(primary);
    }
    fn owner(&self, path: &Path) -> Option<&PathBuf> {
        path.ancestors().find_map(|dir| self.directories.get(dir))
    }
    pub fn add_manifests(&mut self, paths: &[PathBuf]) {
        for path in paths {
            if self.owner(path).is_none() {
                self.register(path, path);
            }
        }
    }
    fn project(&mut self, path: &Path) -> &mut Project {
        self.projects
            .entry(path.into())
            .or_insert_with(|| Project::new(path))
    }
    pub fn connect(&mut self, rows: &mut [Finding], roots: &[PathBuf]) {
        // Keep typed provenance for ownership. The inspector can also walk between the
        // innermost measured folder, its children and containers that mount it.
        let paths: HashMap<_, _> = rows
            .iter()
            .filter_map(|f| Some((f.location()?.to_owned(), f.id().to_owned())))
            .collect();
        let mut neighbours: HashMap<String, Vec<String>> = HashMap::new();
        for f in rows.iter() {
            let mut attach = |path: &Path| {
                if let Some(id) = path.ancestors().find_map(|p| paths.get(p))
                    && id != f.id()
                {
                    neighbours
                        .entry(f.id().into())
                        .or_default()
                        .push(id.clone());
                    neighbours
                        .entry(id.clone())
                        .or_default()
                        .push(f.id().into());
                }
            };
            if let Some(parent) = f.location().and_then(Path::parent) {
                attach(parent);
            }
            f.visit_origins(|o| {
                if o.relation == "bind" {
                    attach(&o.directory);
                }
            });
        }
        for f in rows.iter_mut() {
            if let Some(ids) = neighbours.remove(f.id()) {
                f.connect(ids, []);
            }
        }
        let libraries: Vec<_> = rows
            .iter()
            .filter(|r| r.rule() == "local-library")
            .filter_map(|row| {
                let mut consumers = Vec::new();
                row.visit_origins(|origin| consumers.push(origin.clone()));
                Some((row.location()?.to_owned(), consumers))
            })
            .collect();
        for row in rows {
            if let Some(path) = row.location().map(Path::to_owned) {
                for (_, origins) in libraries
                    .iter()
                    .filter(|(library, _)| path.starts_with(library) || library.starts_with(&path))
                {
                    row.connect([], origins.iter().cloned());
                }
            }
            if let Some(path) = row.location()
                && let Some(owner) = self.owner(path).cloned().or_else(|| {
                    let parent = path.parent()?;
                    roots
                        .iter()
                        .any(|r| parent.starts_with(r))
                        .then(|| parent.to_owned())
                })
            {
                self.project(&owner).link(row, "directory");
            }
            row.visit_origins(|origin| {
                if let Some(owner) = self.owner(&origin.directory).cloned() {
                    self.project(&owner).link(row, &origin.relation);
                }
            });
        }
    }
    pub fn sessions(
        &mut self,
        home: &Path,
        roots: &[PathBuf],
        rows: &mut Vec<Finding>,
    ) -> io::Result<()> {
        let codex = home.join(".codex");
        let db = codex.join("state_5.sqlite");
        if !disk::physical(&db) || !disk::real_file(&db) {
            return Ok(());
        }
        let sql = "SELECT id,cwd,rollout_path,updated_at,archived FROM threads ORDER BY updated_at DESC LIMIT 10001";
        let read = |target: &str| {
            command(
                "sqlite3",
                &[
                    "-init",
                    "/dev/null",
                    "-readonly",
                    "-batch",
                    "-json",
                    target,
                    sql,
                ],
                None,
                5,
                8 * 1024 * 1024,
            )?
            .output()
        };
        let path = db.to_str().unwrap_or("");
        // While Codex is closed its WAL database has no shared-memory file, and a read-only
        // connection cannot create one. An immutable snapshot needs neither.
        let snapshot = format!(
            "file:{}?immutable=1",
            path.replace('%', "%25")
                .replace('?', "%3f")
                .replace('#', "%23")
        );
        let raw = read(path).or_else(|_| read(&snapshot))?;
        if raw.is_empty() {
            return Ok(());
        }
        let records: Vec<IndexedSession> = serde_json::from_slice(&raw)?;
        let truncated = records.len() > 10000;
        for record in records.into_iter().take(10000) {
            record.connect(self, roots, &codex, rows);
        }
        if truncated {
            return Err(io::Error::other("показаны 10 000 последних сессий"));
        }
        Ok(())
    }
    /// The project a session ran in: its checkout, an enclosing project, or the folder itself.
    fn session_owner(&self, cwd: &Path) -> Option<PathBuf> {
        self.owner(cwd)
            .cloned()
            .or_else(|| {
                cwd.ancestors()
                    .find(|p| self.projects.contains_key(*p))
                    .map(Path::to_owned)
            })
            .or_else(|| disk::physical(cwd).then(|| cwd.to_owned()))
    }
    /// Claude Code keeps one folder of session logs per working directory.
    pub fn claude_sessions(
        &mut self,
        home: &Path,
        roots: &[PathBuf],
        rows: &mut Vec<Finding>,
    ) -> io::Result<()> {
        let store = home.join(".claude/projects");
        if !disk::physical(&store) || !store.is_dir() {
            return Ok(());
        }
        let mut folders = fs::read_dir(&store)?
            .take(4096)
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<Vec<_>>>()?;
        folders.sort();
        for dir in folders {
            if let Some(history) = ClaudeHistory::read(&dir)
                && roots.iter().any(|root| history.cwd.starts_with(root))
                && let Some(owner) = self.session_owner(&history.cwd)
            {
                let row = history.finding(&dir);
                for (id, updated_at) in history.logs {
                    let session = Session {
                        id,
                        agent: "claude",
                        cwd: history.cwd.clone(),
                        updated_at,
                        archived: false,
                        related: vec![],
                    };
                    self.project(&owner).add_session(session, Some(&row));
                }
                rows.push(row);
            }
        }
        Ok(())
    }
    /// Leaves out of the projects every root that a look would refuse to open, such as a
    /// submodule's Git folder that Git names as its main checkout: the look's own rule decides.
    /// Their roots are returned, for the guards of every removal. What was linked to such a
    /// root alone goes to the project that holds it, if one does, so that a board shows it.
    pub fn keep_placed(&mut self, home: &Path, roots: &[PathBuf]) -> Vec<PathBuf> {
        let all = std::mem::take(&mut self.projects).into_iter();
        let (placed, aside): (BTreeMap<_, _>, BTreeMap<_, _>) =
            all.partition(|(root, _)| scope::placed(root, home, roots));
        self.projects = placed;
        let linked = self.projects.values().flat_map(Project::linked);
        let linked: HashSet<String> = linked.map(str::to_owned).collect();
        let mut unlisted = Vec::new();
        for (root, project) in aside {
            let mut above = root.ancestors().skip(1);
            if let Some(holder) = above.find(|dir| self.projects.contains_key(*dir)) {
                let holder = holder.to_owned();
                self.project(&holder).take_in(project, &linked);
            }
            unlisted.push(root);
        }
        unlisted
    }
    pub fn finish(self) -> Vec<Project> {
        self.projects.into_values().collect()
    }
}
struct ClaudeHistory {
    cwd: PathBuf,
    /// Session id and modification time, newest first.
    logs: Vec<(String, i64)>,
}
impl ClaudeHistory {
    /// The working directory comes from the newest log's own `cwd` field and must spell the
    /// folder name the way Claude Code does. The conversation itself is not interpreted.
    fn read(dir: &Path) -> Option<Self> {
        if !disk::physical(dir) || !dir.is_dir() {
            return None;
        }
        let mut logs: Vec<(String, i64, PathBuf)> = fs::read_dir(dir)
            .ok()?
            .take(4096)
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let id = path
                    .file_name()?
                    .to_str()?
                    .strip_suffix(".jsonl")?
                    .to_owned();
                let at = crate::timeline::changed(&path)? as i64;
                disk::real_file(&path).then_some((id, at, path))
            })
            .collect();
        logs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let folder = dir.file_name()?.to_str()?;
        let cwd = logs.iter().take(3).find_map(|(_, _, log)| {
            let cwd = sessions::working_folder(log)?;
            let spelled: String = (cwd.to_str()?.chars())
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            (spelled == folder).then_some(cwd)
        })?;
        Some(Self {
            cwd,
            logs: logs.into_iter().map(|(id, at, _)| (id, at)).collect(),
        })
    }
    fn finding(&self, dir: &Path) -> Finding {
        let (bytes, partial) = disk::measure_group(dir, &[dir])
            .first()
            .map_or((0, true), |(_, usage)| *usage);
        Finding::new(
            "claude-sessions",
            "Сессии Claude Code",
            Group::Agents,
            Verdict::Protected,
            Some(dir),
            vec![
                format!(
                    "Журналы {} сессий с рабочей папкой {}.",
                    self.logs.len(),
                    self.cwd.display()
                ),
                "Связь по полю cwd журнала и имени папки. Переписка не читалась.".into(),
            ],
        )
        .measured(bytes, partial)
    }
}
#[derive(Deserialize)]
struct IndexedSession {
    id: String,
    cwd: PathBuf,
    rollout_path: PathBuf,
    updated_at: i64,
    archived: i64,
}
impl IndexedSession {
    fn connect(self, index: &mut Index, roots: &[PathBuf], codex: &Path, rows: &mut Vec<Finding>) {
        if !roots.iter().any(|p| self.cwd.starts_with(p)) {
            return;
        }
        if let Some(owner) = index.session_owner(&self.cwd) {
            let log = self.log(codex);
            let session = Session {
                id: self.id,
                agent: "codex",
                cwd: self.cwd,
                updated_at: self.updated_at,
                archived: self.archived != 0,
                related: vec![],
            };
            index.project(&owner).add_session(session, log.as_ref());
            rows.extend(log);
        }
    }
    fn log(&self, codex: &Path) -> Option<Finding> {
        let p = &self.rollout_path;
        if !["sessions", "archived_sessions"]
            .iter()
            .any(|dir| p.starts_with(codex.join(dir)))
            || !p
                .file_name()?
                .to_str()?
                .ends_with(&format!("{}.jsonl", self.id))
            || !disk::physical(p)
            || !disk::real_file(p)
        {
            return None;
        }
        let meta = fs::metadata(p).ok()?;
        #[cfg(unix)]
        let bytes = {
            use std::os::unix::fs::MetadataExt;
            meta.blocks().saturating_mul(512)
        };
        #[cfg(not(unix))]
        let bytes = meta.len();
        Some(Finding::new("codex-session","Журнал сессии Codex", Group::Agents,Verdict::Protected,Some(p),
            vec!["Связь по индексу Codex и рабочей папке сессии. Содержимое переписки не читалось.".into()]).measured(bytes,false))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn claude_session_folders_join_the_project_named_by_their_own_cwd() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let project = home.join("Work/web-app");
        fs::create_dir_all(project.join("site")).unwrap();
        let spell = |path: &Path| -> String {
            let text = path.to_str().unwrap();
            text.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect()
        };
        let store = home.join(".claude/projects");
        let log = |cwd: &Path| {
            format!(
                "{{\"type\":\"ai-title\"}}\n{{\"type\":\"user\",\"cwd\":{},\"message\":\"x\"}}\n",
                serde_json::to_string(cwd).unwrap()
            )
        };
        let matching = store.join(spell(&project.join("site")));
        fs::create_dir_all(&matching).unwrap();
        fs::write(matching.join("one.jsonl"), log(&project.join("site"))).unwrap();
        fs::write(matching.join("two.jsonl"), log(&project.join("site"))).unwrap();
        // A folder whose name disagrees with its log, and a session outside the scan roots.
        let renamed = store.join(spell(&home.join("Work/web")));
        fs::create_dir_all(&renamed).unwrap();
        fs::write(renamed.join("x.jsonl"), log(&project)).unwrap();
        let outside = store.join(spell(&home.join("tmp")));
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("y.jsonl"), log(&home.join("tmp"))).unwrap();

        let mut index = Index::default();
        index.register(&project, &project);
        let mut rows = Vec::new();
        index
            .claude_sessions(&home, &[home.join("Work")], &mut rows)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].location(), Some(matching.as_path()));
        let report = serde_json::to_value(index.finish()).unwrap();
        let sessions = report[0]["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().all(|s| s["agent"] == "claude"));
        assert_eq!(sessions[0]["related"][0], rows[0].id());
        assert_eq!(report[0]["links"][0]["relation"], "session_log");
    }
}
