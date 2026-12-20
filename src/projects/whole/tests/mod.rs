//! The plan composed from fixture facts: what goes, what stays, what blocks, and what the
//! confirmation token is bound to.
use super::{
    Request,
    apply::{Dock, Hands, Saved},
    facts::{Checkout, Docker, Facts},
    keep::{Given, Held, Keeping},
    plan::{Kind, Plan},
};
use crate::{
    docker::compose::{self, Census, Estate, Kept, Member},
    model::Limit,
    model::{Object, Ticket},
    owner::Parting,
    projects::libraries::{Evidence, Mention},
    vault::{Content, Digests, Fingerprint, Manifest, Part, Readiness},
    worktrees::{Linked, git::Git},
};
use serde_json::{Value, json};

mod keep;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

const ROOT: &str = "/Users/me/Work/atlas";
/// One change to the fixture facts.
type Change = Box<dyn FnOnce(&mut Facts)>;

/// When the fixture's volume was created: days before the
/// export of the fixture began.
const BEFORE: &str = "2027-01-10T09:00:00.5Z";
fn member(kind: compose::Kind, id: &str, name: &str, running: bool) -> Member {
    // A container that has merely run keeps kilobytes of its own.
    let own = kind == compose::Kind::Container;
    let bytes = Some(if own { 20_000 } else { 4_000_000 });
    let mut member = Member::new(kind, id, name, bytes, running);
    match kind {
        compose::Kind::Volume => member.created = Some(BEFORE.into()),
        compose::Kind::Container => {
            member.mounts = vec!["atlas_pg".into()];
        }
        _ => {}
    }
    member
}
/// A linked checkout that is there, idle, inside the home folder and holds nothing of the
/// owner's.
fn linked(path: &str, removable: bool) -> Checkout {
    let object = Object::Worktree {
        main: ROOT.into(),
        path: path.into(),
    };
    let linked = Linked {
        path: path.into(),
        ticket: removable.then(|| Ticket::new(object, "head")),
        locked: false,
        facts: vec![
            "Ветка: fix".into(),
            "Есть изменения в отслеживаемых файлах или индексе.".into(),
        ],
    };
    Checkout {
        linked,
        gone: false,
        unresolved: false,
        elsewhere: false,
        busy: false,
        outside: false,
        holds: None,
    }
}
/// What the fixture's volume looks like, then and now.
const PRINT: Fingerprint = Fingerprint {
    entries: 1_412,
    changed: 1_799_990_000,
    bytes: 48_000_000,
    changes: Some(2_541_586_000_000),
};
fn parting(path: &str, token: Option<&str>) -> Parting {
    Parting {
        path: path.into(),
        bytes: Some(7_000),
        partial: false,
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
        excluded: BTreeMap::from([(root.join("node_modules"), (Some(900_000_000), false))]),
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
        evidence: Evidence::default(),
        limits: vec![],
        keep: Keeping::Archive,
        root,
    }
}
const EXPORT: &str = "/Users/me/Exports/atlas-2026-12-19.qtclean.tar";
/// An export of the fixture project as it stands, holding these volumes.
fn held(volumes: &[&str]) -> Held {
    let part = |kind, name: &str, id: &str| Part {
        id: id.repeat(64),
        kind,
        name: name.into(),
        created: (kind == Content::Volume).then(|| "2027-01-10T09:00:00.500Z".into()),
        in_use: false,
        fingerprint: (kind == Content::Volume).then_some(PRINT),
    };
    let mut snapshots = vec![part(Content::Folder, "atlas", "a")];
    snapshots.extend(volumes.iter().map(|name| part(Content::Volume, name, "b")));
    let manifest = Manifest {
        format: 1,
        project: "atlas".into(),
        root: ROOT.into(),
        taken_at: 1_800_000_000,
        taken_at_ns: Some(1_800_000_000_250_000_000),
        stamp: "1:2:3".into(),
        git: Digests {
            refs: Some("refs".into()),
            tree: Some("tree".into()),
        },
        snapshots,
        excluded: vec![Path::new(ROOT).join("node_modules")],
        bytes: 340_000_000,
        tool: "qtclean 0.7.0".into(),
        restic: "0.19.1".into(),
    };
    Held {
        file: EXPORT.into(),
        manifest: Ok(manifest),
        noted: Ok("c".repeat(64)),
        changed: None,
        missed: vec![],
        prints: volumes
            .iter()
            .map(|name| (name.to_string(), Ok(PRINT)))
            .collect(),
        no_image: false,
    }
}
fn exported(facts: &mut Facts, volumes: &[&str]) {
    facts.keep = Keeping::Export(Box::new(held(volumes)));
}
fn manifest(facts: &mut Facts) -> &mut Manifest {
    match &mut facts.keep {
        Keeping::Export(held) => held.manifest.as_mut().expect("the export reads"),
        _ => panic!("the facts hold an export"),
    }
}
fn stays(plan: &Plan) -> Vec<(Kind, &str, &str)> {
    let stays = plan.stays.iter();
    stays.map(|s| (s.kind, &*s.name, &*s.reason)).collect()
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
        "bytes": null, "effect": plan.steps[0].effect, "trash": false, "lifts": false});
    assert_eq!(document["steps"][0], first);
    // The flags say what the words say: what goes to the Trash, and what lifts a lock.
    for step in document["steps"].as_array().unwrap() {
        let effect = step["effect"].as_str().unwrap();
        assert_eq!(step["trash"], effect.starts_with("В Корзину"), "{step}");
        assert_eq!(step["lifts"], effect.contains("снимает замок"), "{step}");
    }
    assert_eq!(document["steps"][8]["trash"], true);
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
    assert_eq!(
        lines[3],
        "Зависимости: просмотрено 0 манифестов других проектов."
    );
    assert!(
        lines[4].starts_with(
            "1. Снимок в /Users/me/Backups/QtClean: Папка проекта и тома Docker (1) сохраняются"
        ),
        "{text}"
    );
    assert!(
        lines[6].starts_with("3. Том atlas_pg · 4,0 МБ: Удалить том после проверенного снимка"),
        "{text}"
    );
    assert_eq!(
        lines[12],
        "9. Папка /Users/me/Work/atlas · 1,24 ГБ: В Корзину, последним шагом."
    );
    assert!(
        lines[13].starts_with("Останется: образ postgres:16 — из него создан"),
        "{text}"
    );
    assert_eq!(lines.len(), 15);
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
            Box::new(|f| f.evidence.dependant = Some("/Users/me/Work/site/package.json".into())),
        ),
        (
            "Процесс использует",
            Box::new(|f| {
                f.busy = true;
                f.evidence.dependant = Some("/x/Cargo.toml".into());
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

/// What other projects' manifests only mention of the project blocks nothing: the plan names
/// each manifest with its mention, five at most and then how many more, and those that could
/// not be read; it says how many were searched and where the inventory's list of them falls
/// short.
#[test]
fn mentions_and_unread_manifests_are_cautions_and_the_plan_says_what_was_searched() {
    let file = |name: &str| PathBuf::from(format!("/Users/me/Work/{name}/compose.yaml"));
    let plan = composed(|f| {
        let mentions = ["a", "b", "c", "d", "e", "f", "g"]
            .map(|name| (file(name), mention("../atlas", false)));
        f.evidence.mentions = mentions.into();
        f.evidence.mentions[0].1 = mention(&format!("../atlas/{}", "x".repeat(100)), false);
        f.evidence.mentions[1].1 = mention("${PWD}/../atlas", true);
        f.evidence.unread = vec!["/Users/me/Work/h/Gemfile".into()];
        f.evidence.searched = 292;
        f.limits = vec![Limit::Depth];
    });
    assert!(plan.token().is_some() && plan.blockers.is_empty());
    let long = format!("../atlas/{}…", "x".repeat(71));
    let first = format!(
        "В /Users/me/Work/a/compose.yaml упоминается путь к этому проекту: «{long}». Проверьте, \
         не зависит ли тот проект от этой папки."
    );
    let unread = "Манифест /Users/me/Work/h/Gemfile не читается: по нему зависимость не проверена.";
    assert_eq!(plan.cautions.len(), 7, "{:?}", plan.cautions);
    assert_eq!(plan.cautions[0], first);
    let built = "В /Users/me/Work/b/compose.yaml путь, собранный из переменных, заканчивается \
                 именем этой папки: «${PWD}/../atlas».";
    assert_eq!(plan.cautions[1], built);
    assert_eq!(plan.cautions[5], "и ещё 2");
    assert_eq!(plan.cautions[6], unread);
    let value = serde_json::to_value(&plan).unwrap();
    let checked = json!({"manifests": 292, "unread": 1, "partial": true});
    assert_eq!(value["checked"], checked);
    let line = "Зависимости: просмотрено 292 манифеста других проектов; опись не заходила глубже 8 \
                уровней.";
    let text = plan.describe();
    assert!(text.contains(&format!("\n{unread}\n{line}\n1. ")), "{text}");
}

/// Leftovers stand in the plan in the order of their paths, whatever their sizes: two measured
/// only in part, whose sizes come out the other way round at the second look, give the same
/// token. Such a size is shown and summed as a size at least that large.
#[test]
fn leftovers_stand_by_path_and_a_size_measured_in_part_is_at_least() {
    let (a, b) = (
        "/Users/me/Library/Caches/atlas-a",
        "/Users/me/Library/Caches/atlas-b",
    );
    let leftover = |path: &str, bytes: u64| {
        let mut leftover = parting(path, Some(&format!("t-{path}")));
        (leftover.bytes, leftover.partial) = (Some(bytes), true);
        leftover
    };
    let one = composed(|f| f.leftovers = vec![leftover(a, 5_000), leftover(b, 9_000)]);
    let two = composed(|f| f.leftovers = vec![leftover(b, 9_000), leftover(a, 5_000)]);
    assert!(one.token().is_some());
    assert_eq!(one.token(), two.token());
    let value = serde_json::to_value(&one).unwrap();
    let steps = value["steps"].as_array().unwrap().iter();
    let leftovers: Vec<&Value> = steps.filter(|step| step["kind"] == "leftover").collect();
    let paths: Vec<&str> = leftovers
        .iter()
        .map(|step| step["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, [a, b]);
    assert!(
        leftovers.iter().all(|step| step["partial"] == true),
        "{value}"
    );
    let text = one.describe();
    assert!(
        text.contains("остатков вне папки 2 (не меньше 14 КБ)"),
        "{text}"
    );
    assert!(text.contains("atlas-a · не меньше 5 КБ"), "{text}");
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
    // How many manifests were searched is shown, not confirmed: a branch switched in another
    // repository during the snapshot changes it and nothing the owner was told.
    assert_eq!(agreed, token(Box::new(|f| f.evidence.searched += 7)));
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
        // What another project's manifest says of this one, changed since the plan was shown.
        Box::new(|f| {
            let mention = (
                "/Users/me/Work/site/compose.yaml".into(),
                mention("../atlas", false),
            );
            f.evidence.mentions.push(mention);
        }),
        Box::new(|f| f.evidence.unread.push("/Users/me/Work/site/Gemfile".into())),
        Box::new(|f| f.limits.push(Limit::Cap)),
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

    // The choice of what stands in for the project is sealed with it: a plan confirmed for one
    // cannot be carried out under another.
    let stopped = |f: &mut Facts| estate(f).members[0].running = false;
    let kept: Vec<Change> = vec![
        Box::new(|f| f.keep = Keeping::Nothing),
        Box::new(move |f| {
            stopped(f);
            exported(f, &["atlas_pg"]);
        }),
        Box::new(move |f| {
            stopped(f);
            exported(f, &[]);
        }),
        Box::new(move |f| {
            stopped(f);
            exported(f, &["atlas_pg"]);
            let Keeping::Export(held) = &mut f.keep else {
                unreachable!()
            };
            held.noted = Ok("d".repeat(64));
        }),
        Box::new(move |f| {
            stopped(f);
            exported(f, &["atlas_pg"]);
            let Keeping::Export(held) = &mut f.keep else {
                unreachable!()
            };
            held.file = "/Users/me/Exports/atlas-2026-12-19-2.qtclean.tar".into();
        }),
    ];
    let mut seen = vec![agreed, token(Box::new(stopped))];
    for (at, change) in kept.into_iter().enumerate() {
        let changed = token(change);
        assert!(
            !seen.contains(&changed),
            "choice {at} left the token as it was"
        );
        seen.push(changed);
    }
    // Without a snapshot the archive is not used, so its state is not part of the word.
    let nothing = |f: &mut Facts| f.keep = Keeping::Nothing;
    let away = token(Box::new(move |f| {
        nothing(f);
        f.archive.id = Some("repository-2".into());
    }));
    assert_eq!(away, seen[2]);
}

fn pick(document: &Value, keys: &[&str]) -> Value {
    keys.iter().map(|key| document[*key].clone()).collect()
}

/// The Docker engine of a run of the test: what it was asked, in order.
struct Engine<'a> {
    said: RefCell<Vec<String>>,
    /// The owner asks to stop while the engine stops a container.
    stop_on_stop: Option<&'a Cell<bool>>,
}
impl Dock for Engine<'_> {
    fn stop(&self, container: &Member) -> io::Result<()> {
        self.said
            .borrow_mut()
            .push(format!("stop {}", container.name));
        if let Some(asked) = self.stop_on_stop {
            asked.set(true);
        }
        Ok(())
    }
    fn start(&self, container: &Member) -> io::Result<()> {
        self.said
            .borrow_mut()
            .push(format!("start {}", container.name));
        Ok(())
    }
    fn remove(&self, _: &Member) -> io::Result<Option<String>> {
        panic!("nothing is removed before the first step")
    }
}
/// When the owner asks the run to stop.
#[derive(Clone, Copy, PartialEq)]
enum Moment {
    ContainerStop,
    LastTool,
    Relook,
}
/// The run of the fixture's plan with a stop at `moment`: the receipt, and what Docker was
/// asked. A snapshot heeds a stop as the archive does: its first tool does not start.
fn stopped_at(moment: Moment) -> (Value, Vec<String>) {
    let plan = composed(|_| {});
    let asked = Cell::new(false);
    let engine = Engine {
        said: RefCell::new(vec![]),
        stop_on_stop: (moment == Moment::ContainerStop).then_some(&asked),
    };
    let interrupted = || io::Error::new(io::ErrorKind::Interrupted, "Операция прервана.");
    let save = |_: &mut (dyn io::Write + Send)| -> io::Result<Saved> {
        match asked.get() {
            true => Err(interrupted()),
            false => Ok((vec!["s1".into(), "s2".into()], None)),
        }
    };
    let prove = |_: &[&str]| {
        if moment == Moment::LastTool {
            asked.set(true);
            return Err(interrupted());
        }
        Ok(vec![])
    };
    let relook = |_: Option<Given>| {
        if moment == Moment::Relook {
            asked.set(true);
        }
        Ok(())
    };
    let hands = Hands {
        docker: Some(&engine),
        save: &save,
        prove: &prove,
        relook: &relook,
        read: &|_| panic!("no export is read"),
        stop: &|| asked.get(),
    };
    let (dir, home) = (Path::new("/nonexistent"), Path::new("/Users/me"));
    let request = Request {
        report: dir,
        scan: "scan-1",
        project: "p",
        config: dir,
        home,
    };
    let mut progress = Vec::new();
    let receipt = plan.carry_out_with(&request, &mut progress, &hands);
    assert!(progress.is_empty(), "no step was announced");
    let said = engine.said.into_inner();
    (serde_json::to_value(&receipt).unwrap(), said)
}

/// A stop before the first step, at any moment of it, removes nothing, starts the containers
/// stopped for the snapshot again, and says so.
#[test]
fn a_stop_before_the_first_step_starts_the_stopped_containers_again_and_says_so() {
    let again = "Контейнеры, остановленные для снимка, снова запущены: atlas-db-1.";
    let early = "Остановлено по вашей команде до первого шага. Ничего не удалено.";
    let cases = [
        (Moment::ContainerStop, format!("{early} {again}"), json!([])),
        (
            Moment::Relook,
            format!("{early} {again}"),
            json!(["s1", "s2"]),
        ),
        (
            Moment::LastTool,
            format!("Операция прервана. {again}"),
            json!(["s1", "s2"]),
        ),
    ];
    for (moment, stopped, snapshots) in cases {
        let (receipt, said) = stopped_at(moment);
        assert_eq!(receipt["stopped"], stopped.as_str(), "{receipt}");
        assert_eq!(receipt["done"], false);
        assert_eq!(receipt["snapshots"], snapshots);
        assert_eq!(receipt["restarted"], json!(["atlas-db-1"]));
        assert_eq!(said, ["stop atlas-db-1", "start atlas-db-1"]);
        assert_eq!(
            (&receipt["removed"], &receipt["moved"]),
            (&json!([]), &json!([]))
        );
    }
}

fn mention(word: &str, built: bool) -> Mention {
    let word = word.to_owned();
    Mention { word, built }
}
