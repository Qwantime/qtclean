pub(crate) mod libraries;
pub mod owner;
pub mod retire;
pub mod scope;
use crate::{
    disk,
    host::command,
    model::{Finding, Group, Project, Session, Verdict},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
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
    pub fn finish(self) -> Vec<Project> {
        self.projects.into_values().collect()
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
        let owner = index
            .owner(&self.cwd)
            .cloned()
            .or_else(|| {
                self.cwd
                    .ancestors()
                    .find(|p| index.projects.contains_key(*p))
                    .map(Path::to_owned)
            })
            .or_else(|| disk::physical(&self.cwd).then(|| self.cwd.clone()));
        if let Some(owner) = owner {
            let log = self.log(codex);
            let session = Session {
                id: self.id,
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
