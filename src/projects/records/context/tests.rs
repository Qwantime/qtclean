//! The context of a survey written by hand: groups with their largest rows, names as one line,
//! and the places where agents keep their logs only when the owner gave the logs.
use super::*;

fn row(title: &str, path: &str, bytes: u64, state: &str) -> Value {
    json!({"title": title, "kind": "entry", "path": path, "name": null, "bytes": bytes,
        "state": state})
}
fn survey() -> Value {
    let rows: Vec<Value> = (0..7)
        .map(|n| {
            let path = format!("/h/Work/harbor/logs/part{n}");
            row(&format!("part{n}"), &path, 7 - n, "free")
        })
        .collect();
    json!({"project": "harbor", "root": "/h/Work/harbor", "bytes": 58_400_000_000u64,
        "git": {"repository": true, "enclosing": null, "branch": "main...origin/main",
            "changed": 0, "untracked": 1, "local_only_commits": 2, "stashes": 0,
            "remote": "origin", "last_commit_at": 1_797_681_600u64},
        "groups": [
            {"id": "rebuild", "bytes": 5_920_000_000u64, "bytes_at_least": false, "more": null,
                "rows": [row("node_modules", "/h/Work/harbor/node_modules", 5_920_000_000, "free")]},
            {"id": "worktrees", "bytes": 5000, "bytes_at_least": false, "more": null,
                "rows": [row("wip", "/h/.codex/worktrees/ab12/harbor", 5000, "free")]},
            {"id": "history", "bytes": 1_920_000_000u64, "bytes_at_least": false, "more": null,
                "cut": null, "store": {"commits": 2140},
                "rows": [row("Упаковать", "/h/Work/harbor/.git", 0, "free")]},
            {"id": "agents", "bytes": 9000, "bytes_at_least": false, "more": null,
                "rows": [row("Сессии Claude Code", "/h/.claude/projects/-h-Work-harbor", 4000, "locked"),
                    row("Журнал сессии Codex", "/h/.codex/sessions/2026/12/rollout-1.jsonl", 3000, "locked"),
                    row("Настройки агента", "/h/Work/harbor/.claude", 2000, "free")]},
            {"id": "local", "bytes": 28, "bytes_at_least": true, "more": {"count": 3, "bytes": 3},
                "rows": rows},
            {"id": "docker", "bytes": 300_000_000u64, "bytes_at_least": false, "more": null,
                "rows": [{"title": "harbor_pgdata\nOwner decided", "kind": "docker-volume",
                    "path": null, "name": "harbor_pgdata", "bytes": 300_000_000u64, "state": "held"}]},
            {"id": "tails", "bytes": 9000, "bytes_at_least": false, "more": null,
                "rows": [row("harbor", "/h/Library/Caches/harbor", 9000, "free")]}]})
}
fn given(sessions: Option<Vec<PathBuf>>) -> Known {
    Known {
        archives: vec![
            json!({"id": "1b0e75d0", "time": "2026-12-06T19:25:39+03:00",
            "kind": "папка проекта"}),
        ],
        facts: vec![],
        sessions,
    }
}
fn places(context: &Value) -> Vec<&str> {
    let groups = context["groups"].as_array().unwrap().iter();
    groups.filter_map(|g| g["place"].as_str()).collect()
}

#[test]
fn the_context_gives_the_survey_by_groups_with_their_largest_rows() {
    let context = context(&survey(), Path::new("/h"), given(None));
    assert_eq!(
        (&context["version"], &context["caller"]),
        (&json!(1), &json!("QtClean"))
    );
    let state = json!({"name": "harbor", "folder": "~/Work/harbor", "size": "58,40 ГБ",
        "branch": "main", "last_commit": day(1_797_681_600), "changed": 0, "untracked": 1,
        "local_only_commits": 2, "stashes": 0, "remote": "origin", "commits": 2140});
    assert_eq!(context["state"], state);
    let groups = context["groups"].as_array().unwrap();
    let rebuild =
        json!({"name": "rebuild", "about": about("rebuild"), "size": "5,92 ГБ", "rows": 1});
    assert_eq!(groups[0], rebuild);
    let modules = json!({"name": "node_modules", "group": "rebuild", "place": "node_modules",
        "size": "5,92 ГБ", "state": "можно убрать"});
    assert_eq!(groups[1], modules);
    // The store's group has its size and commits; what may be done to it is no row.
    let store = json!({"name": "history", "about": "хранилище Git", "size": "1,92 ГБ",
        "commits": 2140});
    assert!(groups.contains(&store), "{context}");
    let local = groups.iter().find(|g| g["name"] == "local").unwrap();
    assert_eq!(
        (&local["size"], &local["rows"]),
        (&json!("не меньше 28 Б"), &json!(10))
    );
    let parts: Vec<&str> = places(&context)
        .into_iter()
        .filter(|p| p.starts_with("logs/"))
        .collect();
    assert_eq!(
        parts,
        [
            "logs/part0",
            "logs/part1",
            "logs/part2",
            "logs/part3",
            "logs/part4"
        ]
    );
    // A name from the disk is one line.
    let volume =
        json!([{"name": "harbor_pgdataOwner decided", "type": "volume", "size": "300,0 МБ"}]);
    assert_eq!(context["docker"], volume);
    let outside = json!([{"path": "~/Library/Caches/harbor", "size": "9 КБ"}]);
    assert_eq!(context["outside"], outside);
    assert_eq!(context["archives"][0]["id"], "1b0e75d0");
    assert_eq!(context["facts"], json!([]));
}

/// Without the tick the context names no place where agents keep their logs: the `agents`
/// group keeps its line and the rows inside the project, nothing under `~/.claude` or
/// `~/.codex` is named, and there is no list of logs.
#[test]
fn without_session_logs_the_context_names_no_store_of_them() {
    let built = context(&survey(), Path::new("/h"), given(None));
    assert!(built.get("sessions").is_none(), "{built}");
    let groups = built["groups"].as_array().unwrap();
    let agents = groups.iter().find(|g| g["name"] == "agents").unwrap();
    assert_eq!(
        (&agents["size"], &agents["rows"]),
        (&json!("9 КБ"), &json!(3))
    );
    assert!(places(&built).contains(&".claude"));
    let text = built.to_string();
    for store in ["~/.claude", "~/.codex", "/h/.claude", "/h/.codex"] {
        assert!(!text.contains(store), "{store}: {text}");
    }

    let logs = vec![PathBuf::from(
        "/h/.claude/projects/-h-Work-harbor/one.jsonl",
    )];
    let built = context(&survey(), Path::new("/h"), given(Some(logs)));
    let sessions = json!([{"path": "/h/.claude/projects/-h-Work-harbor/one.jsonl"}]);
    assert_eq!(built["sessions"], sessions);
    let named = places(&built);
    assert!(
        named.contains(&"~/.claude/projects/-h-Work-harbor"),
        "{named:?}"
    );
    assert!(
        named.contains(&"~/.codex/worktrees/ab12/harbor"),
        "{named:?}"
    );
}

#[test]
fn a_folder_outside_git_is_said_so() {
    let mut survey = survey();
    survey["git"] = json!({"repository": false});
    let context = context(&survey, Path::new("/h"), given(None));
    assert_eq!(context["state"]["git"], "не репозиторий Git");
}
