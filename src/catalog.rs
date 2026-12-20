use crate::{
    disk,
    model::{CleanupKind, Finding, Group, Verdict},
};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path},
};

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Anchor {
    Home,
    Project,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: String,
    anchor: Anchor,
    path: String,
    title: String,
    group: Group,
    verdict: Verdict,
    reason: String,
    marker: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    schema: u8,
    revision: String,
    rules: Vec<Rule>,
}

fn simple(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['\\', ':'])
        && !s.chars().any(char::is_control)
        && Path::new(s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        && s.split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

impl Catalog {
    pub fn load(extension: Option<&Path>) -> io::Result<Self> {
        let mut core: Self = serde_json::from_str(include_str!("../rules/catalog.json"))?;
        if let Some(path) = extension {
            let extra: Self = serde_json::from_slice(&disk::small_file(path, 256 * 1024)?)?;
            if extra.schema != 1 || extra.rules.len() > 128 || extra.revision.len() > 80 {
                return Err(io::Error::other("неподдерживаемый каталог правил"));
            }
            let mut ids: HashSet<_> = core.rules.iter().map(|r| r.id.clone()).collect();
            for rule in extra.rules {
                core.rules.push(rule.for_extension(&mut ids)?);
            }
            core.revision.push_str(" + ");
            core.revision.push_str(&extra.revision);
        }
        Ok(core)
    }
    pub fn revision(&self) -> String {
        self.revision.clone()
    }
    pub fn home(&self, home: &Path) -> Vec<Finding> {
        let mut hits = Vec::new();
        for rule in self.rules.iter().filter(|r| r.anchor == Anchor::Home) {
            let pattern = Path::new(&rule.path);
            let parent = home.join(pattern.parent().unwrap_or(Path::new("")));
            if !disk::physical(&parent) {
                continue;
            }
            let name = pattern.file_name().unwrap().to_string_lossy();
            if name.ends_with('*') {
                if let Ok(entries) = fs::read_dir(&parent) {
                    for e in entries.flatten() {
                        if rule.takes(&e.file_name().to_string_lossy()) && disk::physical(&e.path())
                        {
                            hits.push(rule.hit(&e.path()));
                        }
                    }
                }
            } else {
                let p = parent.join(name.as_ref());
                if disk::physical(&p) {
                    hits.push(rule.hit(&p));
                }
            }
        }
        hits
    }
    /// The verdict of the built-in home rule `id` when `path` is exactly where that rule finds
    /// its object under `home`, by the same matching as `home`.
    pub(crate) fn home_rule(&self, id: &str, home: &Path, path: &Path) -> Option<Verdict> {
        let rule = self
            .rules
            .iter()
            .find(|r| r.id == id && r.anchor == Anchor::Home)?;
        let pattern = Path::new(&rule.path);
        let parent = home.join(pattern.parent().unwrap_or(Path::new("")));
        let name = path.file_name()?.to_str()?;
        (path.parent() == Some(parent.as_path()) && rule.takes(name)).then_some(rule.verdict)
    }
    pub fn project(&self, dir: &Path, names: &HashSet<String>, hits: &mut Vec<Finding>) {
        for rule in self.rules.iter().filter(|r| r.anchor == Anchor::Project) {
            let pat = Path::new(&rule.path);
            let suffix = pat.parent().unwrap();
            if !suffix.as_os_str().is_empty() && !dir.ends_with(suffix) {
                continue;
            }
            if rule
                .marker
                .as_ref()
                .is_some_and(|m| !names.contains(m) || !disk::real_file(&dir.join(m)))
            {
                continue;
            }
            let end = pat.file_name().unwrap().to_string_lossy();
            if let Some(prefix) = end.strip_suffix('*') {
                for name in names.iter().filter(|n| n.starts_with(prefix)) {
                    rule.project_hit(dir, name, hits);
                }
            } else if names.contains(end.as_ref()) {
                rule.project_hit(dir, &end, hits);
            }
        }
    }
}
impl Rule {
    /// The last name of the rule's path matches: whole, or up to a final `*`.
    fn takes(&self, name: &str) -> bool {
        let last = self.path.rsplit('/').next().unwrap_or_default();
        match last.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => name == last,
        }
    }
    fn for_extension(mut self, ids: &mut HashSet<String>) -> io::Result<Self> {
        if !simple(&self.path)
            || self.path.matches('*').count() > usize::from(self.path.ends_with('*'))
            || self.path.rsplit('/').next() == Some("*")
            || self
                .marker
                .as_ref()
                .is_some_and(|m| !simple(m) || m.contains('/'))
            || self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || self.title.trim().is_empty()
            || !ids.insert(self.id.clone())
            || matches!(
                self.id.as_str(),
                "git-worktree" | "git-unresolved" | "worktree-folder" | "codex-session"
            )
            || self.id.starts_with("docker-")
        {
            return Err(io::Error::other(
                "неверная сигнатура или повтор идентификатора",
            ));
        }
        if self.verdict != Verdict::Protected {
            self.verdict = Verdict::Review;
        }
        Ok(self)
    }
    fn project_hit(&self, dir: &Path, name: &str, hits: &mut Vec<Finding>) {
        let p = dir.join(name);
        if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
            hits.push(self.hit(&p));
        }
    }
    fn hit(&self, path: &Path) -> Finding {
        let f = Finding::new(
            &self.id,
            &self.title,
            self.group,
            self.verdict,
            Some(path),
            vec![self.reason.clone()],
        );
        if disk::preserved(path) {
            return f;
        }
        match self.id.as_str() {
            "npm-content" => f.with_cleanup(CleanupKind::Npm),
            "node-modules" => f.with_cleanup(CleanupKind::Dependency),
            "next-build" if disk::physical(&path.join("cache/webpack")) => {
                f.with_cleanup(CleanupKind::Webpack)
            }
            "cargo-target" => f.with_cleanup(CleanupKind::Cargo),
            _ => f,
        }
    }
}
