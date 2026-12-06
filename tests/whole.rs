//! Removing a whole project as the app and the agent ask for it: the real binary, a
//! disposable project under a private home folder, the real restic and, where it runs, the
//! real Docker engine and Finder Trash. The stand is in `tests/stand`.
#![cfg(target_os = "macos")]
mod lab;
mod stand;
use lab::{Lab, pick, text, tree};
use serde_json::{Value, json};
use stand::{PAYLOAD, Stack, Stand, Trashed, app_allows, docker, everything, mirror_docker};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The Docker tests compare everything the engine holds before and after, so they take turns.
static ENGINE: Mutex<()> = Mutex::new(());

fn kinds(steps: &Value) -> Vec<(&str, &str)> {
    let steps = steps.as_array().unwrap().iter();
    let named = steps.map(|step| {
        let place = step["name"].as_str().or(step["path"].as_str());
        (step["kind"].as_str().unwrap(), place.unwrap())
    });
    named.collect()
}
fn strings<'a>(list: &'a Value, key: &str) -> Vec<&'a str> {
    let items = list.as_array().unwrap().iter();
    items.map(|item| item[key].as_str().unwrap()).collect()
}

/// A stand with an archive and the Docker objects of one run.
struct Docked {
    stand: Stand,
    repo: String,
    restic: PathBuf,
    /// Everything the engine held before the run.
    others: [BTreeSet<String>; 4],
    stack: Stack,
}
/// `None` with a note when restic, Docker or a local image to start from is missing.
fn docked() -> Option<Docked> {
    let (lab, restic) = Lab::with_restic()?;
    if docker(&["version", "--format", "{{.Server.Version}}"]).is_none() {
        eprintln!("Docker недоступен: проверка пропущена");
        return None;
    }
    let repo = lab.setup();
    let stand = Stand::new(lab);
    if !mirror_docker(&stand.home) {
        eprintln!("Docker не отвечает из отдельной домашней папки: проверка пропущена");
        return None;
    }
    let others = everything();
    let stack = Stack::start(&stand.unique, &stand.project)?;
    Some(Docked {
        stand,
        repo,
        restic,
        others,
        stack,
    })
}

/// Without an archive there is no snapshot, so nothing may go: the plan says what is missing
/// and neither the command nor the agent's tool changes anything.
#[test]
fn without_an_archive_the_plan_is_blocked_and_nothing_changes() {
    let stand = Stand::new(Lab::new());
    let (scan, id) = stand.scan(false);
    let before = tree(&stand.project);
    let plan = stand.plan(&scan, &id);
    let archive = pick(&plan["archive"], &["configured", "reachable", "repo"]);
    assert_eq!(archive, json!([false, false, null]));
    assert!(plan["token"].is_null(), "{plan}");
    let blockers = plan["blockers"].as_array().unwrap();
    let missing = |blocker: &Value| {
        let reason = blocker["reason"].as_str().unwrap();
        reason.contains("Архив не настроен")
            && blocker["lift"].as_str().unwrap().contains("Настройте")
    };
    assert!(blockers.iter().any(missing), "{plan}");
    assert_eq!(kinds(&plan["steps"]).last().unwrap().0, "folder");
    let git = pick(
        &plan["git"],
        &["changed", "untracked", "local_only_commits"],
    );
    assert_eq!(git, json!([1, 1, 1]));

    let refused = stand.whole("whole-remove", &scan, &id, Some(&"0".repeat(64)));
    assert!(!refused.status.success() && refused.stdout.is_empty());
    let why = String::from_utf8_lossy(&refused.stderr).into_owned();
    let first = blockers[0]["reason"].as_str().unwrap();
    assert!(why.contains(first), "{why}");

    let mut desk = stand.desk("ask", &scan, &id);
    let shown = desk.call("retire", json!({})).unwrap();
    assert_eq!(shown["ready"], false);
    assert!(shown.get("token").is_none() && !shown.to_string().contains("\"token\""));
    assert_eq!(shown["blockers"], plan["blockers"]);
    let answer = desk.call("retire", json!({"apply": true})).unwrap();
    assert_eq!(answer["done"], false, "{answer}");
    assert_eq!(answer["blockers"], plan["blockers"]);
    // Read-only access refuses before the plan is even made.
    let info = json!({"access": "read", "project": id, "scan": scan});
    fs::write(stand.app().join("desk.json"), info.to_string()).unwrap();
    let denied = desk.call("retire", json!({"apply": true})).unwrap_err();
    assert!(denied.contains("только чтение"), "{denied}");
    assert_eq!(desk.call("retire", json!({})).unwrap()["ready"], false);

    assert_eq!(tree(&stand.project), before);
    let entries = fs::read_dir(stand.app()).unwrap();
    let app: BTreeSet<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
    let untouched = BTreeSet::from(["desk.json".into(), "last.json".into()]);
    assert_eq!(app, untouched);
}

/// plan → one confirmation → snapshot, proof, removal. The snapshot gives back the folder
/// byte for byte and the volume's file; the project's Docker objects are gone and nothing
/// else on the engine or in the home folder changed.
#[test]
fn one_confirmation_archives_and_removes_the_whole_project() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(docked) = docked() else {
        return;
    };
    let (stand, stack, repo) = (&docked.stand, &docked.stack, docked.repo.as_str());
    let mut trashed = Trashed::default();
    let [leftover, by_name, sessions] = stand.satellites();
    let (scan, id) = stand.scan(true);

    let plan = stand.plan(&scan, &id);
    eprintln!("whole-plan: {plan}");
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    let token = plan["token"].as_str().unwrap();
    let archive = ["configured", "reachable", "repo", "volumes"];
    assert_eq!(
        pick(&plan["archive"], &archive),
        json!([true, true, repo, stack.volumes])
    );
    let (deps, build) = (
        stand.project.join("node_modules"),
        stand.project.join("target"),
    );
    let excluded = strings(&plan["archive"]["excluded"], "path");
    assert_eq!(excluded, [text(&deps), text(&build)]);
    let git = [
        "repository",
        "changed",
        "untracked",
        "local_only_commits",
        "stashes",
    ];
    assert_eq!(pick(&plan["git"], &git), json!([true, 1, 1, 1, 0]));
    // Exactly the objects of this run, in the order they go. Anything else here would be
    // somebody else's, and the test stops before a single removal.
    let mut steps = vec![("snapshot", repo), ("container", stack.container.as_str())];
    steps.extend(
        stack
            .volumes
            .iter()
            .map(|volume| ("volume", volume.as_str())),
    );
    let docker_steps = steps.len() + 2;
    steps.extend([
        ("image", stack.image.as_str()),
        ("network", stack.network.as_str()),
        ("leftover", text(&leftover)),
        ("session_log", text(&sessions)),
        ("folder", text(&stand.project)),
    ]);
    assert_eq!(kinds(&plan["steps"]), steps, "{plan}");
    // A volume made by hand and a folder that only shares the project's name are not the
    // project's to go.
    let stays = [
        ("volume", stack.external.as_str()),
        ("leftover", text(&by_name)),
    ];
    assert_eq!(kinds(&plan["stays"]), stays, "{plan}");
    // The container, its image, the network, the hand-made volume and the project's own.
    let objects = stack.left().len();
    assert_eq!(objects, 4 + stack.volumes.len());

    // A token for another state of the project confirms nothing.
    let stale = stand.whole("whole-remove", &scan, &id, Some(&"0".repeat(64)));
    let why = String::from_utf8_lossy(&stale.stderr).into_owned();
    let changed = why.contains("изменился после показа плана");
    assert!(!stale.status.success() && changed, "{why}");
    let again = stand.plan(&scan, &id);
    assert_eq!(again["token"], token, "a look changes nothing");

    let before = tree(&stand.project);
    let neighbour = tree(&stand.home.join("Work/other"));
    let mut desk = stand.desk("full", &scan, &id);
    let explained = desk.call("retire", json!({})).unwrap();
    assert_eq!(explained["ready"], true);
    assert!(explained.get("token").is_none() && !explained.to_string().contains(token));
    assert_eq!(explained["steps"], plan["steps"]);
    // The owner's standing permission is not the owner's word on this: an answer that does
    // not repeat what was asked removes nothing.
    let apply = json!({"apply": true, "reason": "проект закрыт"});
    let standing = app_allows(stand.app(), false);
    let unanswered = desk.call("retire", apply.clone()).unwrap();
    assert_eq!(standing.join().unwrap()["kind"], "retire");
    assert_eq!(unanswered["done"], false, "{unanswered}");
    assert!(stack.left().len() == objects && stack.running());
    assert_eq!(tree(&stand.project), before);

    let owner = app_allows(stand.app(), true);
    let receipt = desk.call("retire", apply).unwrap();
    eprintln!("receipt: {receipt}");
    let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
    let places = moved.iter().filter_map(|m| m["trash"].as_str());
    trashed.0.extend(places.map(PathBuf::from));
    let shown = owner.join().unwrap();
    let asked = pick(&shown, &["kind", "tool", "note"]);
    assert_eq!(asked, json!(["retire", "retire", "проект закрыт"]));
    assert_eq!(shown["items"], plan["steps"]);
    eprintln!("the owner is shown:\n{}", shown["detail"].as_str().unwrap());
    let detail: Vec<&str> = shown["detail"].as_str().unwrap().lines().collect();
    let title = format!("Удалить проект {} целиком · ", stand.name);
    let counted = format!("контейнеров 1 · томов {}", stack.volumes.len());
    assert!(detail[0].starts_with(&title), "{detail:?}");
    assert!(detail[0].contains(&counted) && detail[0].contains("журналов сессий 1"));
    assert_eq!(
        detail[1],
        "Git: изменённых файлов 1, неотслеживаемых 1, коммитов только на этом Mac 1, stash 0. \
         Всё это сохранит снимок."
    );
    assert_eq!(detail[2], "Вне снимка: node_modules, target.");
    assert_eq!(detail.len(), 3 + steps.len() + stays.len(), "{detail:?}");
    assert_eq!(shown["cautions"], json!([detail[1]]));

    // The receipt: a proven snapshot of the folder and of every volume, the Docker objects
    // in the order they went, three moves to the Trash, and what was left alone.
    assert_eq!(pick(&receipt, &["done", "stopped"]), json!([true, null]));
    assert_eq!(receipt["archive"], repo);
    assert_eq!(kinds(&receipt["kept"]), stays);
    let ids = receipt["snapshots"].as_array().unwrap().iter();
    let ids: Vec<&str> = ids.map(|id| id.as_str().unwrap()).collect();
    assert_eq!(ids.len(), 1 + stack.volumes.len());
    let proofs = receipt["verified"].as_array().unwrap();
    assert_eq!(proofs.len(), ids.len());
    for (proof, id) in proofs.iter().zip(&ids) {
        assert_eq!(pick(proof, &["checked", "errors"]), json!(["snapshot", 0]));
        assert_eq!(proof["snapshot"]["id"], *id);
    }
    assert_eq!(kinds(&receipt["removed"]), steps[1..docker_steps]);
    let sources = strings(&receipt["moved"], "source");
    let gone = [text(&leftover), text(&sessions), text(&stand.project)];
    assert_eq!(sources, gone);
    let journal = fs::read_to_string(stand.app().join("desk.moved")).unwrap();
    let journal = journal
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    assert_eq!(journal.collect::<Vec<Value>>(), moved);

    // Gone from the engine and from the home folder; the folder lies in the Trash as it was.
    assert_eq!(stack.left(), [stack.external.as_str()]);
    assert!(!stand.project.exists() && !leftover.exists() && !sessions.exists());
    assert!(by_name.join("cache.bin").exists());
    assert_eq!(tree(&trashed.0[2]), before);
    // With the hand-made volume removed, the engine holds exactly what it held before this
    // run: nothing of the owner's went and nothing of the run stayed behind.
    stack.remove_external();
    assert_eq!(everything(), docked.others);
    assert_eq!(tree(&stand.home.join("Work/other")), neighbour);
    assert!(stand.home.join("remote.git").is_dir());

    // The archive gives all of it back: the folder with `.git`, the commit that was never
    // pushed and the work that was never committed, and the file the volume held.
    let listed = stand.lab.done(&["snapshots", "--project", &stand.name]);
    let label = "перед удалением проекта";
    let folder = pick(&listed[0], &["id", "kind", "label"]);
    assert_eq!(folder, json!([ids[0], "project", label]));
    // The volumes were saved in the order of their names.
    let payload = 1 + stack.volumes.binary_search(&stack.volume).unwrap();
    let volume = pick(&listed[payload], &["id", "kind", "volume"]);
    assert_eq!(volume, json!([ids[payload], "volume", stack.volume]));
    let mut kept = before.clone();
    kept.retain(|path, _| !path.starts_with("node_modules") && !path.starts_with("target"));
    let restore = ["restore", "--snapshot", ids[0], "--original"];
    let back = stand.lab.done(&restore);
    let restored = pick(&back, &["target", "verified"]);
    assert_eq!(restored, json!([stand.project, true]));
    assert_eq!(tree(&stand.project), kept);
    assert!(kept.contains_key(Path::new(".git/HEAD")) && kept.contains_key(Path::new("notes.txt")));
    let unsaved = fs::read_to_string(stand.project.join("src/main.rs")).unwrap();
    assert_eq!(unsaved, "fn main() { todo!() }");
    let volume = ids[payload];
    let wrong = ["restore", "--snapshot", volume, "--original"];
    let not_a_folder = stand.lab.refused(&wrong, "");
    assert!(not_a_folder.contains("хранит том Docker"), "{not_a_folder}");
    let stream = stand.lab.path("stream");
    let unfold = ["restore", "--snapshot", volume, "--target", text(&stream)];
    stand.lab.done(&unfold);
    let stream = fs::File::open(stream.join(format!("{}.tar", stack.volume))).unwrap();
    let mut note = String::new();
    for entry in tar::Archive::new(stream).entries().unwrap() {
        let mut entry = entry.unwrap();
        if entry.path().unwrap().ends_with("note.txt") {
            entry.read_to_string(&mut note).unwrap();
        }
    }
    assert_eq!(note.trim(), PAYLOAD);
    let check = ["--repo", repo, "--insecure-no-password", "check"];
    assert!(stand.lab.by_hand(&docked.restic, &check, b""));
}

/// A snapshot that cannot be taken whole stops the run before anything is removed: the
/// container that was stopped for it works again and everything is where it was.
#[test]
fn a_snapshot_that_fails_leaves_the_project_as_it_was() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Root reads every file, so there is nothing to fail on.
    let Some(docked) = docked().filter(|_| unsafe { libc::getuid() } != 0) else {
        return;
    };
    let (stand, stack) = (&docked.stand, &docked.stack);
    let (scan, id) = stand.scan(true);
    let before = tree(&stand.project);
    let objects = stack.left().len();
    // A file restic cannot read, in the folder since before the plan.
    let closed = stand.project.join("notes.txt");
    let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let plan = stand.plan(&scan, &id);
    let token = plan["token"].as_str().expect("nothing blocks the plan");
    assert!(stack.running());

    let out = stand.whole("whole-remove", &scan, &id, Some(token));
    mode(0o644);
    assert!(out.status.success(), "a receipt is an answer: {out:?}");
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    eprintln!("receipt of a stopped run: {receipt}");
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(stopped.contains("Последний снимок неполон"), "{stopped}");
    let nothing = ["snapshots", "verified", "removed", "moved"];
    assert_eq!(pick(&receipt, &nothing), json!([[], [], [], []]));
    // The snapshot's progress went to stderr, one JSON object per line.
    let progress = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines = progress.lines().map(serde_json::from_str::<Value>);
    assert!(
        lines
            .map(Result::unwrap)
            .all(|step| step["progress"] == "backup")
    );

    assert!(stack.running(), "the container works again");
    assert_eq!(stack.left().len(), objects);
    assert_eq!(tree(&stand.project), before);
    assert!(!stand.app().join("desk.moved").exists());
    let Docked { stack, others, .. } = docked;
    drop(stack);
    assert_eq!(everything(), others);
}
