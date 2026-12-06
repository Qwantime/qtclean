//! The plan composed from fixture facts: what goes, what stays, what blocks, and what the
//! confirmation token is bound to.
use super::{
    facts::{Docker, Facts},
    git::Git,
    plan::{Kind, Plan},
};
use crate::{
    docker::compose::{self, Census, Estate, Kept, Member},
    model::{Object, Ticket},
    owner::Parting,
    vault::Readiness,
    worktrees::Linked,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const ROOT: &str = "/Users/me/Work/atlas";
/// One change to the fixture facts.
type Change = Box<dyn FnOnce(&mut Facts)>;

fn member(kind: compose::Kind, id: &str, name: &str, running: bool) -> Member {
    // A container that has merely run keeps kilobytes of its own.
    let own = kind == compose::Kind::Container;
    Member {
        kind,
        id: id.into(),
        name: name.into(),
        bytes: Some(if own { 20_000 } else { 4_000_000 }),
        running,
        transient: false,
    }
}
fn linked(path: &str, removable: bool) -> Linked {
    let object = Object::Worktree {
        main: ROOT.into(),
        path: path.into(),
    };
    Linked {
        path: path.into(),
        ticket: removable.then(|| Ticket::new(object, "head")),
        facts: vec![
            "Ветка: fix".into(),
            "Есть изменения в отслеживаемых файлах или индексе.".into(),
        ],
    }
}
fn parting(path: &str, token: Option<&str>) -> Parting {
    Parting {
        path: path.into(),
        bytes: Some(7_000),
        token: token.map(str::to_owned),
        reason: token
            .is_none()
            .then(|| "Объект использует работающий процесс.".into()),
    }
}
/// A project with one of everything, ready to go.
fn facts() -> Facts {
    let root = PathBuf::from(ROOT);
    let estate = Estate {
        members: vec![
            member(
                compose::Kind::Container,
                &"a".repeat(64),
                "atlas-db-1",
                true,
            ),
            member(compose::Kind::Volume, "atlas_pg", "atlas_pg", false),
            member(compose::Kind::Image, "sha256:1", "atlas-web:latest", false),
            member(
                compose::Kind::Network,
                &"9".repeat(64),
                "atlas_default",
                false,
            ),
        ],
        kept: vec![Kept {
            kind: compose::Kind::Image,
            name: "postgres:16".into(),
            reason: "из него создан также контейнер вне проекта: other-db-1".into(),
        }],
        intruders: vec![],
    };
    Facts {
        scan: "scan-1".into(),
        project: "p".into(),
        stamp: "1:2:3".into(),
        bytes: Some(1_240_000_000),
        git: Git {
            repository: true,
            changed: Some(1),
            untracked: Some(0),
            local_only_commits: Some(2),
            stashes: Some(0),
            refs: Some("refs".into()),
            tree: Some("tree".into()),
            ..Git::default()
        },
        archive: Readiness {
            configured: true,
            reachable: true,
            repo: Some("/Users/me/Backups/QtClean".into()),
            id: Some("repository-1".into()),
            problem: None,
        },
        archive_inside: false,
        excluded: BTreeMap::from([(root.join("node_modules"), Some(900_000_000))]),
        docker: Docker::Listed(estate),
        worktrees: vec![linked("/Users/me/.claude/worktrees/atlas-fix", true)],
        leftovers: vec![
            parting("/Users/me/Library/Caches/atlas", Some("leftover-1")),
            parting("/Users/me/Library/Application Support/atlas", None),
        ],
        sessions: vec![parting(
            "/Users/me/.claude/projects/-Users-me-Work-atlas",
            Some("log-1"),
        )],
        busy: false,
        dependant: None,
        root,
    }
}
fn estate(facts: &mut Facts) -> &mut Estate {
    match &mut facts.docker {
        Docker::Listed(estate) => estate,
        _ => panic!("the fixture lists Docker"),
    }
}
fn composed(change: impl FnOnce(&mut Facts)) -> Plan {
    let mut facts = facts();
    change(&mut facts);
    Plan::compose(facts)
}

#[test]
fn the_plan_lists_every_step_in_the_order_it_runs_and_what_stays() {
    let plan = composed(|_| {});
    let kinds: Vec<Kind> = plan.steps.iter().map(|step| step.kind).collect();
    let order = [
        Kind::Snapshot,
        Kind::Container,
        Kind::Volume,
        Kind::Image,
        Kind::Network,
        Kind::Worktree,
        Kind::Leftover,
        Kind::SessionLog,
        Kind::Folder,
    ];
    assert_eq!(kinds, order);
    assert!(plan.blockers.is_empty());
    assert_eq!(plan.token().map(str::len), Some(64));
    let stays: Vec<_> = plan.stays.iter().map(|s| (s.kind, &*s.name)).collect();
    let kept = [
        (Kind::Image, "postgres:16"),
        (
            Kind::Leftover,
            "/Users/me/Library/Application Support/atlas",
        ),
    ];
    assert_eq!(stays, kept);

    let document = serde_json::to_value(&plan).unwrap();
    assert_eq!(document["project"], "atlas");
    assert_eq!(document["archive"]["volumes"], json!(["atlas_pg"]));
    let excluded = json!([{"path": "/Users/me/Work/atlas/node_modules", "bytes": 900_000_000}]);
    assert_eq!(document["archive"]["excluded"], excluded);
    let first = json!({"kind": "snapshot", "name": null, "path": "/Users/me/Backups/QtClean",
        "bytes": null, "effect": plan.steps[0].effect});
    assert_eq!(document["steps"][0], first);
    assert_eq!(document["steps"][2]["name"], "atlas_pg");
    assert_eq!(
        document["steps"][8]["path"].as_str(),
        Some(ROOT),
        "the folder goes last"
    );
    let git = json!({"repository": true, "enclosing": null, "branch": null, "changed": 1,
        "untracked": 0, "local_only_commits": 2, "stashes": 0});
    assert_eq!(document["git"], git);

    let text = plan.describe();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "Удалить проект atlas целиком · 1,24 ГБ · контейнеров 1 (20 КБ) · томов 1 (4,0 МБ) · \
         образов 1 (4,0 МБ) · сетей 1 (4,0 МБ) · рабочих копий 1 · остатков вне папки 1 (7 КБ) · \
         журналов сессий 1 (7 КБ)"
    );
    assert_eq!(
        lines[1],
        "Git: изменённых файлов 1, неотслеживаемых 0, коммитов только на этом Mac 2, stash 0. \
         Всё это сохранит снимок."
    );
    assert_eq!(lines[2], "Вне снимка: node_modules.");
    assert!(
        lines[3].starts_with(
            "1. Снимок в /Users/me/Backups/QtClean: Папка проекта и тома Docker (1) сохраняются"
        ),
        "{text}"
    );
    assert!(
        lines[5].starts_with("3. Том atlas_pg · 4,0 МБ: Удалить том после проверенного снимка"),
        "{text}"
    );
    assert_eq!(
        lines[11],
        "9. Папка /Users/me/Work/atlas · 1,24 ГБ: В Корзину, последним шагом."
    );
    assert!(
        lines[12].starts_with("Останется: образ postgres:16 — из него создан"),
        "{text}"
    );
    assert_eq!(lines.len(), 14);
}

#[test]
fn every_obstacle_is_a_blocker_that_says_what_lifts_it_and_withholds_the_token() {
    let root = Path::new(ROOT);
    // Another project's container mounts a folder of this one.
    let foreign = json!([{"Id": "c".repeat(64), "Names": ["/other-web-1"], "State": "exited",
        "Labels": {"com.docker.compose.project.working_dir": "/Users/me/Work/other"},
        "Mounts": [{"Type": "bind", "Source": "/Users/me/Work/atlas/uploads"}]}]);
    let census = Census {
        containers: foreign,
        volumes: json!({}),
        images: json!([]),
        networks: json!([]),
    };
    let mounted = Estate::of(root, &census).unwrap();
    let obstacles: [(&str, Change); 12] = [
        (
            "подключает /Users/me/Work/atlas/uploads",
            Box::new(|f| f.docker = Docker::Listed(mounted)),
        ),
        // What a container holds outside its volumes is in no snapshot.
        (
            "atlas-db-1 хранит больше мегабайта своих файлов вне томов",
            Box::new(|f| estate(f).members[0].bytes = Some(1_000_000)),
        ),
        (
            "Docker не сказал, сколько своих файлов контейнер atlas-db-1",
            Box::new(|f| estate(f).members[0].bytes = None),
        ),
        // Stopping such a container removes it and its unnamed volumes before the snapshot.
        (
            "atlas-db-1 запущен с автоудалением",
            Box::new(|f| estate(f).members[0].transient = true),
        ),
        (
            "не чистая или не слита. Ветка: fix Есть изменения",
            Box::new(|f| {
                f.worktrees
                    .push(linked("/Users/me/.claude/worktrees/atlas-wip", false))
            }),
        ),
        ("Процесс использует", Box::new(|f| f.busy = true)),
        (
            "Архив не настроен",
            Box::new(|f| f.archive = Readiness::default()),
        ),
        (
            "Архив недоступен. Хранилище не найдено",
            Box::new(|f| {
                f.archive.reachable = false;
                f.archive.problem = Some("Хранилище не найдено: /Volumes/Backup.".into());
            }),
        ),
        (
            "внутри папки проекта",
            Box::new(|f| f.archive_inside = true),
        ),
        (
            "Docker не запущен",
            Box::new(|f| f.docker = Docker::Stopped { listed: true }),
        ),
        (
            "манифест другого проекта: /Users/me/Work/site",
            Box::new(|f| f.dependant = Some("/Users/me/Work/site".into())),
        ),
        (
            "Процесс использует",
            Box::new(|f| {
                f.busy = true;
                f.dependant = Some("/x".into());
            }),
        ),
    ];
    for (reason, obstacle) in obstacles {
        let plan = composed(obstacle);
        assert!(plan.token().is_none(), "{reason}");
        let blocker = &plan.blockers[0];
        assert!(blocker.reason.contains(reason), "{}", blocker.reason);
        assert!(
            blocker.lift.ends_with(", затем запросите план заново."),
            "{}",
            blocker.lift
        );
        // The plan still shows what would go, and nothing can be confirmed.
        assert_eq!(plan.steps.last().map(|step| step.kind), Some(Kind::Folder));
        assert!(plan.confirm("anything").is_err());
        assert!(plan.describe().contains("\nМешает: "));
    }
    // A stopped engine with nothing of the project known to it is only a note.
    let quiet = composed(|f| f.docker = Docker::Stopped { listed: false });
    assert!(quiet.token().is_some() && quiet.blockers.is_empty());
    assert_eq!(quiet.stays[0].kind, Kind::Docker);
    assert_eq!(quiet.steps.len(), 5);
    let none = composed(|f| f.docker = Docker::Absent);
    assert!(none.token().is_some() && none.stays.len() == 1);
}

#[test]
fn the_token_changes_with_every_fact_it_binds() {
    let token = |change: Change| {
        let plan = composed(change);
        plan.token().expect("no blockers").to_owned()
    };
    let agreed = token(Box::new(|_| {}));
    assert_eq!(agreed, token(Box::new(|_| {})));
    // A size is shown, not confirmed: a log that grew does not undo the owner's word.
    assert_eq!(agreed, token(Box::new(|f| f.bytes = Some(1))));
    let changes: Vec<Change> = vec![
        Box::new(|f| f.scan = "scan-2".into()),
        Box::new(|f| f.project = "q".into()),
        Box::new(|f| f.stamp = "1:2:4".into()),
        Box::new(|f| f.git.refs = Some("moved".into())),
        Box::new(|f| f.git.tree = None),
        Box::new(|f| f.archive.repo = Some("/Volumes/Other".into())),
        Box::new(|f| f.archive.id = Some("repository-2".into())),
        Box::new(|f| f.excluded.clear()),
        Box::new(|f| estate(f).members[0].id = "b".repeat(64)),
        Box::new(|f| estate(f).members[1].id = "atlas_pg2".into()),
        Box::new(|f| drop(estate(f).members.remove(2))),
        Box::new(|f| estate(f).kept.clear()),
        Box::new(|f| f.docker = Docker::Absent),
        Box::new(|f| f.worktrees.clear()),
        Box::new(|f| f.worktrees[0] = linked("/Users/me/.claude/worktrees/other", true)),
        Box::new(|f| f.leftovers[0].token = Some("leftover-2".into())),
        Box::new(|f| drop(f.leftovers.remove(1))),
        Box::new(|f| f.sessions[0].token = Some("log-2".into())),
        Box::new(|f| f.sessions.clear()),
    ];
    let mut seen = vec![agreed.clone()];
    for (at, change) in changes.into_iter().enumerate() {
        let changed = token(change);
        assert!(
            !seen.contains(&changed),
            "change {at} left the token as it was"
        );
        seen.push(changed);
    }
    let plan = composed(|_| {});
    assert!(plan.confirm(&agreed).is_ok());
    let stale = plan.confirm(&seen[1]).unwrap_err().to_string();
    assert!(stale.contains("изменился после показа плана"), "{stale}");
}
