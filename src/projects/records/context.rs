//! The context QtArchitect is given with `--context`: what the engine already knows of the
//! project, from the survey, the archive and the inventory, with no search of its own.
//! QtArchitect makes every item a fact a record may cite and quotes it under the record's
//! sources, so the values are written for the owner: in Russian, sizes as Finder shows them,
//! places from the project folder, every name from the disk one bounded line. Without the
//! owner's tick for session logs the context names no place where agents keep them.

use super::index::day;
use crate::projects::{prompt::plain, sheet::size};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// A group gives this many of its largest rows.
const ROWS: usize = 5;
/// Docker objects, leftovers and snapshots, at most this many of each.
const LISTED: usize = 20;

/// What the context holds beside the survey.
pub(super) struct Known {
    /// The archive's snapshots of the project, each `{"id","time","kind"}`.
    pub archives: Vec<Value>,
    pub facts: Vec<String>,
    /// The session logs, only when the owner gave them.
    pub sessions: Option<Vec<PathBuf>>,
}

/// A place as the owner reads it: from the project folder inside it, from the home folder
/// outside it.
fn place(root: &Path, home: &Path, path: &Path) -> String {
    match (path.strip_prefix(root), path.strip_prefix(home)) {
        (Ok(inside), _) if path != root => inside.display().to_string(),
        (_, Ok(rest)) => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}
fn about(group: &str) -> &'static str {
    match group {
        "rebuild" => "сборки и зависимости: их возвращает сборка или установка",
        "worktrees" => "связанные рабочие копии Git",
        "history" => "хранилище Git",
        "agents" => "журналы сессий и файлы агентов",
        "backups" => "резервные копии и данные восстановления",
        "local" => "вне Git, не распознано",
        _ => "прочее",
    }
}
fn state_said(state: &str) -> &'static str {
    match state {
        "free" => "можно убрать",
        "locked" => "под замком",
        _ => "остаётся",
    }
}
/// A name or a place from the disk as one bounded line.
fn line(text: &str) -> Value {
    plain(text, 300).into()
}
/// An object of the pairs whose values are known.
fn known(pairs: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Value {
    let pairs = pairs
        .into_iter()
        .filter_map(|(k, v)| Some((k.to_owned(), v?)));
    Value::Object(pairs.collect::<Map<_, _>>())
}
fn sized(bytes: &Value) -> Option<Value> {
    bytes.as_u64().map(|bytes| size(bytes).into())
}

/// The folder and its Git facts, as the survey found them.
fn state(survey: &Value, root: &Path, home: &Path, commits: Option<Value>) -> Value {
    let git = &survey["git"];
    let number = |key: &str| Some(git[key].clone()).filter(|v| v.is_u64());
    let mut pairs = vec![
        ("name", survey["project"].as_str().map(line)),
        ("folder", Some(line(&place(root, home, root)))),
        ("size", sized(&survey["bytes"])),
    ];
    if git["repository"] != true {
        pairs.push(("git", Some("не репозиторий Git".into())));
        return known(pairs);
    }
    let branch = git["branch"]
        .as_str()
        .map(|b| b.split("...").next().unwrap_or(b));
    let enclosing = git["enclosing"].as_str();
    pairs.extend([
        (
            "repository",
            enclosing.map(|top| line(&place(root, home, Path::new(top)))),
        ),
        ("branch", branch.map(line)),
        (
            "last_commit",
            git["last_commit_at"].as_u64().map(|at| day(at).into()),
        ),
        ("changed", number("changed")),
        ("untracked", number("untracked")),
        ("local_only_commits", number("local_only_commits")),
        ("stashes", number("stashes")),
        ("remote", git["remote"].as_str().map(line)),
        ("commits", commits),
    ]);
    known(pairs)
}

/// A group with its size and how many rows it has, then its largest rows that may be named.
/// The Git store's group has its commits instead: its rows are what may be done to it, not
/// what lies in it.
fn group(
    group: &Value,
    place: &dyn Fn(&Value) -> String,
    named: &dyn Fn(&Value) -> bool,
) -> Vec<Value> {
    let id = group["id"].as_str().unwrap_or_default();
    let rows = group["rows"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let store = id == "history";
    let count = rows.len() as u64 + group["more"]["count"].as_u64().unwrap_or(0);
    let held = sized(&group["bytes"]).map(|size| match group["bytes_at_least"] == true {
        true => format!("не меньше {}", size.as_str().unwrap_or_default()).into(),
        false => size,
    });
    let mut items = vec![known([
        ("name", Some(id.into())),
        ("about", Some(about(id).into())),
        ("size", held),
        ("rows", (!store).then(|| count.into())),
        ("commits", commits(group)),
    ])];
    let largest = rows.iter().filter(|row| named(row));
    let largest = largest.take(if store { 0 } else { ROWS });
    items.extend(largest.map(|row| {
        let state = state_said(row["state"].as_str().unwrap_or_default());
        known([
            ("name", row["title"].as_str().map(line)),
            ("group", Some(id.into())),
            ("place", Some(line(&place(row)))),
            ("size", sized(&row["bytes"])),
            ("state", Some(state.into())),
        ])
    }));
    items
}
/// The commits the Git store's group counted.
fn commits(group: &Value) -> Option<Value> {
    Some(group["store"]["commits"].clone()).filter(Value::is_u64)
}
fn docker(row: &Value) -> Value {
    let kind = row["kind"].as_str().unwrap_or_default();
    known([
        ("name", row["title"].as_str().map(line)),
        ("type", Some(line(kind.trim_start_matches("docker-")))),
        ("size", sized(&row["bytes"])),
    ])
}

/// The context of version 1 for the survey's project.
pub(super) fn context(survey: &Value, home: &Path, given: Known) -> Value {
    let root = PathBuf::from(survey["root"].as_str().unwrap_or_default());
    let place = |row: &Value| match row["path"].as_str() {
        Some(path) => place(&root, home, Path::new(path)),
        None => row["name"].as_str().unwrap_or_default().to_owned(),
    };
    let leftover = |row: &Value| {
        known([
            ("path", Some(line(&place(row)))),
            ("size", sized(&row["bytes"])),
        ])
    };
    // Without the tick no row names where agents keep their logs: not a session store the
    // inventory linked to the project, and nothing under `~/.claude` or `~/.codex`.
    let logs = given.sessions.is_some();
    let stores = [home.join(".claude"), home.join(".codex")];
    let named = |row: &Value| {
        let Some(path) = row["path"].as_str().map(Path::new) else {
            return true;
        };
        let store = stores.iter().any(|store| path.starts_with(store));
        let agents = row["group"] == "agents" && !path.starts_with(&root);
        logs || !(store || agents)
    };
    let (mut groups, mut docker_objects, mut outside, mut stored) = (vec![], vec![], vec![], None);
    for listed in survey["groups"].as_array().into_iter().flatten() {
        let id = listed["id"].as_str().unwrap_or_default();
        // A row knows its group for the question whether it may be named.
        let mut listed = listed.clone();
        for row in listed["rows"].as_array_mut().into_iter().flatten() {
            row["group"] = id.into();
        }
        let rows = listed["rows"].as_array().into_iter().flatten();
        let rows = rows.filter(|row| named(row)).take(LISTED);
        match id {
            "docker" => docker_objects.extend(rows.map(docker)),
            "tails" => outside.extend(rows.map(leftover)),
            _ => {
                stored = stored.or(commits(&listed));
                groups.extend(group(&listed, &place, &named));
            }
        }
    }
    let archives: Vec<Value> = given.archives.into_iter().take(LISTED).collect();
    let mut context = json!({
        "version": 1,
        "caller": "QtClean",
        "state": state(survey, &root, home, stored),
        "groups": groups,
        "docker": docker_objects,
        "archives": archives,
        "outside": outside,
        "facts": given.facts,
    });
    if let Some(sessions) = given.sessions {
        let logs = sessions.iter().map(|path| json!({"path": path}));
        context["sessions"] = Value::Array(logs.collect());
    }
    context
}

#[cfg(test)]
mod tests;
