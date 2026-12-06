//! Removing a whole project as the app and the agent ask for it: the real binary, a
//! disposable project under a private home folder, the real restic and, where it runs, the
//! real Docker engine and Finder Trash. The stand is in `tests/stand`.
#![cfg(target_os = "macos")]
mod lab;
mod stand;
use lab::{Lab, pick, text, tree};
use serde_json::{Value, json};
use stand::{PAYLOAD, Stack, Stand, Trashed, docker, everything, mirror_docker, owner_allows};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn kinds(steps: &Value) -> Vec<(&str, &str)> {
    let steps = steps.as_array().unwrap().iter();
    let named = steps.map(|step| {
        let place = step["name"].as_str().or(step["path"].as_str());
        (step["kind"].as_str().unwrap(), place.unwrap())
    });
    named.collect()
}

/// Without an archive there is no snapshot, so nothing may go: the plan says what is missing
/// and neither the command nor the agent's tool changes anything.
#[test]
fn without_an_archive_the_plan_is_blocked_and_nothing_changes() {
    let stand = Stand::new(Lab::new());
    let (scan, id) = stand.scan(false);
    let before = tree(&stand.project);
    let plan = stand.plan(&scan, &id);
    assert_eq!(
        pick(&plan["archive"], &["configured", "reachable", "repo"]),
        json!([false, false, null])
    );
    assert!(plan["token"].is_null(), "{plan}");
    let blockers = plan["blockers"].as_array().unwrap();
    let missing = |blocker: &Value| {
        let reason = blocker["reason"].as_str().unwrap();
        reason.contains("Архив не настроен")
            && blocker["lift"].as_str().unwrap().contains("Настройте")
    };
    assert!(blockers.iter().any(missing), "{plan}");
    assert_eq!(kinds(&plan["steps"]).last().unwrap().0, "folder");
    assert_eq!(
        pick(
            &plan["git"],
            &["changed", "untracked", "local_only_commits"]
        ),
        json!([1, 1, 1])
    );

    let refused = stand.whole("whole-remove", &scan, &id, Some(&"0".repeat(64)));
    assert!(!refused.status.success() && refused.stdout.is_empty());
    let why = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        why.contains(blockers[0]["reason"].as_str().unwrap()),
        "{why}"
    );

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
    let app: BTreeSet<_> = fs::read_dir(stand.app())
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .iter()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(
        app,
        BTreeSet::from(["desk.json".into(), "last.json".into()])
    );
}

/// plan → one confirmation → snapshot, proof, removal. The snapshot gives back the folder
/// byte for byte and the volume's file; the project's Docker objects are gone and nothing
/// else on the engine or in the home folder changed.
#[test]
fn one_confirmation_archives_and_removes_the_whole_project() {
    let Some((lab, restic)) = Lab::with_restic() else {
        return;
    };
    if docker(&["version", "--format", "{{.Server.Version}}"]).is_none() {
        eprintln!("Docker недоступен: проверка пропущена");
        return;
    }
    let repo = lab.setup();
    let stand = Stand::new(lab);
    if !mirror_docker(&stand.home) {
        eprintln!("Docker не отвечает из отдельной домашней папки: проверка пропущена");
        return;
    }
    let others = everything();
    let Some(stack) = Stack::start(&stand.unique, &stand.project) else {
        return;
    };
    let mut trashed = Trashed::default();
    let (leftover, sessions) = stand.satellites();
    let (scan, id) = stand.scan(true);

    let plan = stand.plan(&scan, &id);
    eprintln!("whole-plan: {plan}");
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    let token = plan["token"].as_str().unwrap();
    assert_eq!(
        pick(
            &plan["archive"],
            &["configured", "reachable", "repo", "volumes"]
        ),
        json!([true, true, repo, stack.volumes])
    );
    let excluded: Vec<&str> = plan["archive"]["excluded"]
        .as_array()
        .unwrap()
        .iter()
        .map(|excluded| excluded["path"].as_str().unwrap())
        .collect();
    let (deps, build) = (
        stand.project.join("node_modules"),
        stand.project.join("target"),
    );
    assert_eq!(excluded, [text(&deps), text(&build)]);
    assert_eq!(
        pick(
            &plan["git"],
            &[
                "repository",
                "changed",
                "untracked",
                "local_only_commits",
                "stashes"
            ]
        ),
        json!([true, 1, 1, 1, 0])
    );
    // Exactly the objects of this run, in the order they go. Anything else here would be
    // somebody else's, and the test stops before a single removal.
    let mut steps = vec![
        ("snapshot", repo.as_str()),
        ("container", stack.container.as_str()),
    ];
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
    assert_eq!(plan["stays"], json!([]));
    let objects = stack.left().len();
    assert_eq!(objects, docker_steps - 1);

    // A token for another state of the project confirms nothing.
    let stale = stand.whole("whole-remove", &scan, &id, Some(&"0".repeat(64)));
    let why = String::from_utf8_lossy(&stale.stderr).into_owned();
    assert!(
        !stale.status.success() && why.contains("изменился после показа плана"),
        "{why}"
    );
    assert_eq!(stack.left().len(), objects);
    assert_eq!(
        stand.plan(&scan, &id)["token"],
        token,
        "a look changes nothing"
    );

    let before = tree(&stand.project);
    let neighbour = tree(&stand.home.join("Work/other"));
    let mut desk = stand.desk("ask", &scan, &id);
    let explained = desk.call("retire", json!({})).unwrap();
    assert_eq!(explained["ready"], true);
    assert!(explained.get("token").is_none() && !explained.to_string().contains(token));
    assert_eq!(explained["steps"], plan["steps"]);

    let owner = owner_allows(stand.app());
    let receipt = desk
        .call("retire", json!({"apply": true, "reason": "проект закрыт"}))
        .unwrap();
    eprintln!("receipt: {receipt}");
    let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
    trashed.0.extend(
        moved
            .iter()
            .filter_map(|m| Some(PathBuf::from(m["trash"].as_str()?))),
    );
    let shown = owner.join().unwrap();
    assert_eq!(
        pick(&shown, &["kind", "tool", "note"]),
        json!(["retire", "retire", "проект закрыт"])
    );
    assert_eq!(shown["items"], plan["steps"]);
    eprintln!("the owner is shown:\n{}", shown["detail"].as_str().unwrap());
    let detail: Vec<&str> = shown["detail"].as_str().unwrap().lines().collect();
    assert!(
        detail[0].starts_with(&format!("Удалить проект {} целиком · ", stand.name)),
        "{detail:?}"
    );
    let counted = format!("контейнеров 1 · томов {}", stack.volumes.len());
    assert!(
        detail[0].contains(&counted) && detail[0].contains("журналов сессий 1"),
        "{detail:?}"
    );
    assert_eq!(
        detail[1],
        "Git: изменённых файлов 1, неотслеживаемых 1, коммитов только на этом Mac 1, stash 0. \
         Всё это сохранит снимок."
    );
    assert_eq!(detail[2], "Вне снимка: node_modules, target.");
    assert_eq!(
        detail.len(),
        3 + steps.len(),
        "one line per step: {detail:?}"
    );
    assert_eq!(shown["cautions"], json!([detail[1]]));

    // The receipt: a proven snapshot of the folder and of every volume, the Docker objects
    // in the order they went, three moves to the Trash.
    assert_eq!(
        pick(&receipt, &["done", "stopped", "kept"]),
        json!([true, null, []])
    );
    let ids: Vec<&str> = receipt["snapshots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 1 + stack.volumes.len());
    assert_eq!(receipt["verified"].as_array().unwrap().len(), ids.len());
    for (proof, id) in receipt["verified"].as_array().unwrap().iter().zip(&ids) {
        assert_eq!(pick(proof, &["checked", "errors"]), json!(["snapshot", 0]));
        assert_eq!(proof["snapshot"]["id"], *id);
    }
    let removed: Vec<_> = receipt["removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["kind"].as_str().unwrap(), r["name"].as_str().unwrap()))
        .collect();
    assert_eq!(removed, steps[1..docker_steps]);
    let sources: Vec<&str> = moved
        .iter()
        .map(|m| m["source"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        [text(&leftover), text(&sessions), text(&stand.project)]
    );
    let journal = fs::read_to_string(stand.app().join("desk.moved")).unwrap();
    let journal: Vec<Value> = journal
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(journal, moved);

    // Gone from the engine and from the home folder; the folder lies in the Trash as it was.
    assert_eq!(stack.left(), [""; 0]);
    assert!(!stand.project.exists() && !leftover.exists() && !sessions.exists());
    assert_eq!(tree(&trashed.0[2]), before);
    // The engine holds exactly what it held before this run: nothing of the owner's went
    // and nothing of the run stayed behind.
    assert_eq!(everything(), others);
    assert_eq!(tree(&stand.home.join("Work/other")), neighbour);
    assert!(stand.home.join("remote.git").is_dir());

    // The archive gives all of it back: the folder with `.git`, the commit that was never
    // pushed and the work that was never committed, and the file the volume held.
    let listed = stand.lab.done(&["snapshots", "--project", &stand.name]);
    assert_eq!(
        pick(&listed[0], &["id", "kind", "label"]),
        json!([ids[0], "project", "перед удалением проекта"])
    );
    // The volumes were saved in the order of their names.
    let payload = 1 + stack.volumes.binary_search(&stack.volume).unwrap();
    assert_eq!(
        pick(&listed[payload], &["id", "kind", "volume"]),
        json!([ids[payload], "volume", stack.volume])
    );
    let mut kept = before.clone();
    kept.retain(|path, _| !path.starts_with("node_modules") && !path.starts_with("target"));
    let back = stand
        .lab
        .done(&["restore", "--snapshot", ids[0], "--original"]);
    assert_eq!(
        pick(&back, &["target", "verified"]),
        json!([stand.project, true])
    );
    assert_eq!(tree(&stand.project), kept);
    assert!(kept.contains_key(Path::new(".git/HEAD")) && kept.contains_key(Path::new("notes.txt")));
    assert_eq!(
        fs::read_to_string(stand.project.join("src/main.rs")).unwrap(),
        "fn main() { todo!() }"
    );
    let volume = ids[payload];
    let not_a_folder = stand
        .lab
        .refused(&["restore", "--snapshot", volume, "--original"], "");
    assert!(not_a_folder.contains("хранит том Docker"), "{not_a_folder}");
    let stream = stand.lab.path("stream");
    stand
        .lab
        .done(&["restore", "--snapshot", volume, "--target", text(&stream)]);
    let stream = fs::File::open(stream.join(format!("{}.tar", stack.volume))).unwrap();
    let mut note = String::new();
    for entry in tar::Archive::new(stream).entries().unwrap() {
        let mut entry = entry.unwrap();
        if entry.path().unwrap().ends_with("note.txt") {
            entry.read_to_string(&mut note).unwrap();
        }
    }
    assert_eq!(note.trim(), PAYLOAD);
    let check = ["--repo", &repo, "--insecure-no-password", "check"];
    assert!(stand.lab.by_hand(&restic, &check, b""));
}
