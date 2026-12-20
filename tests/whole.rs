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

/// A folder of session logs that is not the project's alone is no step of the plan, whatever
/// stands in for the project: it stays with the board's reason. So does one with a log whose
/// head names no working folder, and one with more logs than are read.
#[test]
fn a_folder_of_logs_that_is_not_the_project_s_alone_stays_under_every_keep() {
    let stand = Stand::new(Lab::new());
    let [_, _, sessions] = stand.satellites();
    // `~/Work/depot_…` is spelled as `~/Work/depot-…` is: Claude Code keeps its logs here too.
    let other = stand
        .home
        .join("Work")
        .join(stand.name.replacen('-', "_", 1));
    let older = sessions.join("two.jsonl");
    let log = json!({"type": "user", "cwd": other, "message": "x"});
    fs::write(&older, format!("{log}\n")).unwrap();
    let file = fs::File::options().write(true).open(&older).unwrap();
    let day = std::time::Duration::from_secs(86_400);
    file.set_modified(std::time::SystemTime::now() - day)
        .unwrap();
    let (scan, id) = stand.scan(false);
    let shared = format!(
        "В этой папке лежат и журналы другой рабочей папки (~/Work/{}): Claude Code дал двум \
         папкам одно имя. Разберите её вручную в Finder.",
        other.file_name().unwrap().to_str().unwrap()
    );
    let export = format!("export:{}", text(&stand.lab.path("exports/none.qtclean")));
    let stays = |reason: &str| {
        for keep in ["archive", "none", &export] {
            let plan = stand.plan_keeping(&scan, &id, keep);
            let steps = plan["steps"].as_array().unwrap();
            let stepped = steps
                .iter()
                .any(|step| step["path"].as_str() == Some(text(&sessions)));
            assert!(!stepped, "{keep}: {plan}");
            let stay = json!({"kind": "session_log", "name": text(&sessions), "reason": reason});
            assert!(
                plan["stays"].as_array().unwrap().contains(&stay),
                "{keep}: {plan}"
            );
        }
    };
    stays(&shared);
    fs::write(&older, "{\"type\":\"summary\"}\n").unwrap();
    stays(
        "В этой папке есть журнал, рабочая папка которого не прочитана (two.jsonl): он может \
         быть журналом другой папки. Разберите её вручную в Finder.",
    );
    let line = json!({"type": "user", "cwd": stand.project, "message": "x"});
    for n in 0..400 {
        fs::write(sessions.join(format!("n{n}.jsonl")), format!("{line}\n")).unwrap();
    }
    fs::remove_file(&older).unwrap();
    stays(
        "Папка журналов проверена не вся: в ней больше 400 журналов. Разберите её вручную в \
         Finder.",
    );
}

const PASSWORD: &str = "depot-export-4Kq9w";
const NO_SNAPSHOT: &str = "Без снимка объекты Docker остаются на месте.";

/// Exports `project` into the lab's `exports` without the folders the plan leaves out: the
/// receipt.
fn export(stand: &Stand, project: &Path, excluded: &Value, volumes: &[String]) -> Value {
    let (exports, app) = (stand.lab.path("exports"), stand.app());
    fs::create_dir_all(&exports).unwrap();
    let mut args = vec!["export", "--config", text(&app), "--project", text(project)];
    args.extend(["--to", text(&exports)]);
    let paths = strings(excluded, "path");
    for path in &paths {
        args.extend(["--exclude", path]);
    }
    for volume in volumes {
        args.extend(["--volume", volume]);
    }
    let out = stand.vault(&args, &format!("{PASSWORD}\n"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn reasons(plan: &Value) -> Vec<&str> {
    strings(&plan["blockers"], "reason")
}

/// Writes each manifest of the neighbour, before the inventory lists it, and returns its path.
fn manifests(other: &Path, names: &[&str]) -> Vec<PathBuf> {
    let paths = names.iter().map(|name| other.join(name));
    let paths: Vec<PathBuf> = paths.collect();
    for path in &paths {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{}").unwrap();
    }
    paths
}
fn cautions(plan: &Value) -> Vec<&str> {
    let cautions = plan["cautions"].as_array().unwrap().iter();
    cautions.map(|caution| caution.as_str().unwrap()).collect()
}

/// What a neighbour's parsed manifest proves blocks the plan: a key its tool reads for a path
/// into the project, through a link too. What its text only mentions is a caution the plan names
/// with the mention, and the token stands. One that cannot be read is a caution of its own.
#[test]
fn a_neighbour_s_parsed_manifest_blocks_and_what_its_text_mentions_is_a_caution() {
    let stand = Stand::new(Lab::new());
    let other = stand.home.join("Work/other");
    let [npm, gems] = manifests(&other, &["package.json", "Gemfile"])
        .try_into()
        .unwrap();
    let (scan, id) = stand.scan(false);
    let plan = || stand.plan_keeping(&scan, &id, "none");
    let dependant = format!(
        "На папку ссылается манифест другого проекта: {}.",
        text(&other)
    );
    let lenient = "{\"name\": \"other\", // it's ours\n\"dependencies\": {\"pad\": \"^1.0.0\",},}";
    fs::write(&npm, lenient).unwrap();
    let made = plan();
    assert_eq!(
        (&made["blockers"], &made["cautions"]),
        (&json!([]), &json!([])),
        "{made}"
    );
    let checked = &made["checked"];
    assert!(
        checked["manifests"].as_u64() >= Some(3) && checked["partial"] == false,
        "{made}"
    );
    assert!(made["token"].is_string(), "{made}");
    let portal = format!(
        r#"{{"resolutions": {{"depot": "portal:../{}"}}}}"#,
        stand.name
    );
    fs::write(&npm, portal).unwrap();
    let blocked = plan();
    eprintln!("plan with a dependant a parsed manifest proves: {blocked}");
    assert!(reasons(&blocked).contains(&dependant.as_str()), "{blocked}");
    assert!(blocked["token"].is_null(), "{blocked}");
    let home = format!(
        r#"{{"dependencies": {{"depot": "~/Work/{}"}}}}"#,
        stand.name
    );
    fs::write(&npm, home).unwrap();
    assert!(reasons(&plan()).contains(&dependant.as_str()));
    fs::remove_file(&npm).unwrap();
    let elsewhere = stand.lab.path("elsewhere.json");
    let naming = format!(
        r#"{{"dependencies": {{"depot": "file:../{}"}}}}"#,
        stand.name
    );
    fs::write(&elsewhere, naming).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &npm).unwrap();
    assert!(reasons(&plan()).contains(&dependant.as_str()));
    fs::remove_file(&npm).unwrap();
    // Not JSON, and the path written without quotes: only a mention.
    let mention = format!("~/Work/{}/src", stand.name);
    fs::write(&npm, format!("{{'name': 'other', 'src': {mention}}}")).unwrap();
    let made = plan();
    eprintln!("plan with a mention in a neighbour's manifest: {made}");
    let caution = format!(
        "В {} упоминается путь к этому проекту: «{mention}». Проверьте, не зависит ли тот \
         проект от этой папки.",
        text(&npm)
    );
    assert_eq!(cautions(&made), [caution.as_str()], "{made}");
    assert!(
        made["blockers"] == json!([]) && made["token"].is_string(),
        "{made}"
    );
    fs::write(&npm, "{}").unwrap();
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: the rest is skipped");
        return;
    }
    fs::set_permissions(&gems, fs::Permissions::from_mode(0o000)).unwrap();
    let made = plan();
    fs::set_permissions(&gems, fs::Permissions::from_mode(0o644)).unwrap();
    let unread = format!(
        "Манифест {} не читается: по нему зависимость не проверена.",
        text(&gems)
    );
    assert_eq!(cautions(&made), [unread.as_str()], "{made}");
    assert_eq!(made["checked"]["unread"], 1, "{made}");
    assert!(made["token"].is_string(), "{made}");
}

/// A neighbour's package.json as people write them, a script with escaped quotes and a comma
/// left before a blank line and the closing brace, is read as parsed: no caution, a token.
#[test]
fn a_package_json_with_a_comma_before_a_blank_line_and_escaped_quotes_leaves_no_caution() {
    let stand = Stand::new(Lab::new());
    let other = stand.home.join("Work/other");
    let [npm] = manifests(&other, &["package.json"]).try_into().unwrap();
    let (scan, id) = stand.scan(false);
    let manifest = "{\n  \"name\": \"other\",\n  \"scripts\": {\n    \"build\": \"echo \\\"built\\\"\"\n  },\n  \"dependencies\": {\n    \"@x/a\": \"^1.0.0\",\n    \"@y/b-c\": \"^2.10.0\",\n\n  },\n  \"devDependencies\": {}\n}\n";
    fs::write(npm, manifest).unwrap();
    let plan = stand.plan_keeping(&scan, &id, "none");
    assert_eq!(plan["cautions"], json!([]), "{plan}");
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    assert!(plan["token"].is_string(), "{plan}");
}

/// Manifests of every kind mention the project: a workspace whose Cargo.toml does not parse,
/// a Go module, a requirements file in a folder that is no project, a submodule's path in the
/// `.gitmodules` of the folder around the project. Each is a caution, never a blocker.
#[test]
fn every_kind_of_manifest_that_mentions_the_project_is_a_caution() {
    let stand = Stand::new(Lab::new());
    let work = stand.home.join("Work");
    let other = work.join("other");
    let names = ["go.mod", "py/requirements.txt"];
    let [go, pip] = manifests(&other, &names).try_into().unwrap();
    let [modules] = manifests(&work, &[".gitmodules"]).try_into().unwrap();
    let mono = work.join("mono");
    fs::create_dir_all(mono.join("crates")).unwrap();
    fs::write(mono.join("Cargo.toml"), "[workspace\n").unwrap();
    let (scan, id) = stand.scan(false);
    let plan = || stand.plan_keeping(&scan, &id, "none");
    let name = &stand.name;
    let written = [
        (
            &go,
            format!("module other\nreplace example.com/depot => ../{name}\n"),
            format!("../{name}"),
        ),
        (&pip, format!("-e ../../{name}\n"), format!("../../{name}")),
        (
            &modules,
            format!("[submodule \"depot\"]\n\tpath = {name}\n"),
            name.clone(),
        ),
        (
            &mono.join("Cargo.toml"),
            format!("[workspace\nmembers = [\"../{name}\"]\n"),
            format!("../{name}"),
        ),
    ];
    for (file, text, mention) in written {
        fs::write(file, text).unwrap();
        let made = plan();
        let caution = format!(
            "В {} упоминается путь к этому проекту: «{mention}». Проверьте, не зависит ли тот \
             проект от этой папки.",
            self::text(file)
        );
        assert_eq!(cautions(&made), [caution.as_str()], "{made}");
        assert!(
            made["blockers"] == json!([]) && made["token"].is_string(),
            "{made}"
        );
        fs::write(file, "{}").unwrap();
    }
}

/// The token covers what other manifests say of the project: a mention written after the plan
/// was shown changes it, and the confirmation given for the old plan is refused with nothing
/// removed.
#[test]
fn a_mention_written_after_the_plan_voids_its_token() {
    let stand = Stand::new(Lab::new());
    let other = stand.home.join("Work/other");
    let [compose] = manifests(&other, &["compose.yaml"]).try_into().unwrap();
    let (scan, id) = stand.scan(false);
    let shown = stand.plan_keeping(&scan, &id, "none");
    let token = shown["token"]
        .as_str()
        .expect("a plan to confirm")
        .to_owned();
    let mount = format!(
        "services:\n  web:\n    volumes:\n      - ../{}:/var/www\n",
        stand.name
    );
    fs::write(&compose, mount).unwrap();
    let now = stand.plan_keeping(&scan, &id, "none");
    assert_eq!(cautions(&now).len(), 1, "{now}");
    assert_ne!(now["token"].as_str(), Some(token.as_str()), "{now}");
    let refused = stand.keeping("whole-remove", &scan, &id, Some(&token), Some("none"));
    assert!(!refused.status.success(), "{refused:?}");
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(why.contains("изменился"), "{why}");
    assert!(stand.project.join("src/lib.rs").is_file());
}

/// An inventory made before the scan listed the manifests of every kind still serves: its
/// manifest folders and project roots are read, and the plan says the list falls short.
#[test]
fn an_older_inventory_is_searched_as_far_as_it_goes_and_says_so() {
    let stand = Stand::new(Lab::new());
    let other = stand.home.join("Work/other");
    let [npm] = manifests(&other, &["package.json"]).try_into().unwrap();
    let (scan, id) = stand.scan(false);
    let saved = stand.app().join("last.json");
    let mut report: Value = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
    report.as_object_mut().unwrap().remove("sources");
    fs::write(&saved, report.to_string()).unwrap();
    let naming = format!(
        r#"{{"dependencies": {{"depot": "file:../{}"}}}}"#,
        stand.name
    );
    fs::write(npm, naming).unwrap();
    let plan = stand.plan_keeping(&scan, &id, "none");
    let dependant = format!(
        "На папку ссылается манифест другого проекта: {}.",
        text(&other)
    );
    assert!(reasons(&plan).contains(&dependant.as_str()), "{plan}");
    assert_eq!(plan["checked"]["partial"], true, "{plan}");
}

/// An export made just now stands in for the snapshot; one that is not an export, is of
/// another project or is older than the project's last change does not. Each choice has a
/// token of its own.
#[test]
fn a_proven_export_stands_in_for_the_snapshot_until_the_project_changes() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    lab.setup();
    let stand = Stand::new(lab);
    let (scan, id) = stand.scan(false);
    let archived = stand.plan(&scan, &id);
    eprintln!("whole-plan: {archived}");
    assert_eq!(archived["keep"], "archive");
    assert_eq!(kinds(&archived["steps"])[0].0, "snapshot");
    let nothing = stand.plan_keeping(&scan, &id, "none");
    eprintln!("whole-plan --keep none: {nothing}");
    assert_eq!(pick(&nothing, &["keep", "blockers"]), json!(["none", []]));
    assert!(
        kinds(&nothing["steps"])
            .iter()
            .all(|(kind, _)| *kind != "snapshot")
    );

    let receipt = export(
        &stand,
        &stand.project,
        &archived["archive"]["excluded"],
        &[],
    );
    let file = receipt["file"].as_str().unwrap();
    let keep = format!("export:{file}");
    let standing = stand.plan_keeping(&scan, &id, &keep);
    eprintln!("whole-plan --keep export: {standing}");
    assert_eq!(
        pick(&standing, &["keep", "blockers"]),
        json!(["export", []]),
        "{standing}"
    );
    assert_eq!(kinds(&standing["steps"])[0], ("export", file));
    let shown = pick(&standing["export"], &["file", "sha256", "volumes"]);
    assert_eq!(shown, json!([file, receipt["sha256"], []]));
    let tokens = [&archived, &nothing, &standing].map(|plan| plan["token"].as_str().unwrap());
    assert!(tokens[0] != tokens[1] && tokens[1] != tokens[2] && tokens[0] != tokens[2]);

    // Not an export, an export of another project, and no file at all.
    let note = receipt["note"].as_str().unwrap();
    let other = stand.home.join("Work/other");
    let theirs = export(&stand, &other, &json!([]), &[]);
    let theirs = theirs["file"].as_str().unwrap();
    let gone = format!("{file}.gone");
    for (wrong, reason) in [
        (note, "не файл выгрузки QtClean"),
        (theirs, "сделана из другой папки"),
        (gone.as_str(), "не найден"),
    ] {
        let plan = stand.plan_keeping(&scan, &id, &format!("export:{wrong}"));
        assert!(plan["token"].is_null(), "{plan}");
        assert!(reasons(&plan)[0].contains(reason), "{plan}");
    }

    // A file the owner had changed before the export changes once more: Git sees the same
    // state, the file's own change time does not.
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    fs::write(
        stand.project.join("src/main.rs"),
        "fn main() { todo!(\"later\") }",
    )
    .unwrap();
    let changed = stand.plan_keeping(&scan, &id, &keep);
    eprintln!("whole-plan --keep export after a change: {changed}");
    assert!(changed["token"].is_null(), "{changed}");
    let reason = reasons(&changed)[0];
    assert!(
        reason.starts_with("Проект изменился после выгрузки"),
        "{reason}"
    );
    let lift = strings(&changed["blockers"], "lift")[0];
    assert_eq!(lift, "Выгрузите его заново, затем запросите план заново.");
    let token = tokens[2];
    let refused = stand.keeping("whole-remove", &scan, &id, Some(token), Some(&keep));
    let why = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!refused.status.success() && why.contains(reason), "{why}");
}

/// The file stands in only as it was when the export was made: one byte changed after the
/// plan stops the removal at its first step, and nothing goes.
#[test]
fn a_damaged_export_stops_the_removal_before_anything_goes() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let stand = Stand::new(lab);
    let (scan, id) = stand.scan(false);
    let plan = stand.plan(&scan, &id);
    let receipt = export(&stand, &stand.project, &plan["archive"]["excluded"], &[]);
    let file = PathBuf::from(receipt["file"].as_str().unwrap());
    let keep = format!("export:{}", text(&file));
    let planned = stand.plan_keeping(&scan, &id, &keep);
    let token = planned["token"].as_str().unwrap().to_owned();
    let before = tree(&stand.project);

    // One byte past the manifest changes: the file still reads as an export of the project.
    let mut bytes = fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::write(&file, &bytes).unwrap();
    let again = stand.plan_keeping(&scan, &id, &keep);
    assert_eq!(
        again["token"],
        token.as_str(),
        "a plan reads the note, not the whole file"
    );

    let out = stand.keeping("whole-remove", &scan, &id, Some(&token), Some(&keep));
    assert!(out.status.success(), "a receipt is an answer: {out:?}");
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut trashed = Trashed::new(&stand.unique);
    let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
    trashed.0.extend(
        moved
            .iter()
            .filter_map(|m| m["trash"].as_str())
            .map(PathBuf::from),
    );
    eprintln!("receipt of a damaged export: {receipt}");
    let stopped = receipt["stopped"].as_str().unwrap();
    assert!(stopped.contains("не совпадает с SHA-256"), "{stopped}");
    assert!(stopped.ends_with("Ничего не удалено."), "{stopped}");
    let nothing = ["removed", "moved", "restarted", "snapshots"];
    assert_eq!(pick(&receipt, &nothing), json!([[], [], [], []]));
    assert_eq!(
        pick(&receipt, &["done", "keep", "export"]),
        json!([false, "export", null])
    );
    // The export was the first step, and the only one announced.
    let progress = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines: Vec<Value> = progress
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 1, "{progress}");
    assert_eq!(
        pick(&lines[0], &["progress", "index", "kind", "path"]),
        json!(["step", 1, "export", text(&file)])
    );
    assert_eq!(tree(&stand.project), before);
}

/// Without a snapshot every Docker object of the project stays; with an export that holds
/// none of its volumes, the volumes stay and the rest of Docker goes after the export.
#[test]
fn docker_objects_stay_without_a_snapshot_and_volumes_an_export_lacks_stay_with_it() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(docked) = docked() else {
        return;
    };
    let (stand, stack) = (&docked.stand, &docked.stack);
    let (scan, id) = stand.scan(true);
    let objects = stack.left().len();
    let archived = stand.plan(&scan, &id);
    let nothing = stand.plan_keeping(&scan, &id, "none");
    eprintln!("whole-plan --keep none: {nothing}");
    assert_eq!(nothing["blockers"], json!([]), "{nothing}");
    assert_ne!(nothing["token"], archived["token"]);
    let steps = kinds(&nothing["steps"]);
    let docker = ["snapshot", "container", "volume", "image", "network"];
    assert!(
        steps.iter().all(|(kind, _)| !docker.contains(kind)),
        "{nothing}"
    );
    let stays = nothing["stays"].as_array().unwrap();
    let without = |name: &str| {
        stays
            .iter()
            .any(|stay| stay["name"] == name && stay["reason"] == NO_SNAPSHOT)
    };
    let mut ours = vec![
        stack.container.as_str(),
        stack.image.as_str(),
        stack.network.as_str(),
    ];
    ours.extend(stack.volumes.iter().map(String::as_str));
    for name in &ours {
        assert!(without(name), "{name}: {nothing}");
    }
    assert!(
        stays
            .iter()
            .any(|stay| stay["name"] == stack.external.as_str())
    );

    let receipt = export(stand, &stand.project, &archived["archive"]["excluded"], &[]);
    let file = receipt["file"].as_str().unwrap();
    let plan = stand.plan_keeping(&scan, &id, &format!("export:{file}"));
    eprintln!("whole-plan --keep export without volumes: {plan}");
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    let steps = kinds(&plan["steps"]);
    assert_eq!(steps[0], ("export", file));
    let named = |kind: &str| steps.iter().any(|(k, name)| *k == kind && !name.is_empty());
    assert!(
        named("container") && named("image") && named("network"),
        "{plan}"
    );
    assert!(!named("volume"), "{plan}");
    let lacking = "Тома нет в выгрузке, поэтому он остаётся на месте.";
    for volume in &stack.volumes {
        let kept = |stay: &&Value| stay["name"] == volume.as_str() && stay["reason"] == lacking;
        assert!(
            plan["stays"].as_array().unwrap().iter().any(|s| kept(&s)),
            "{plan}"
        );
    }
    // A look changes nothing.
    assert!(stack.running() && stack.left().len() == objects);
}

/// The removal of a run that must succeed: its receipt, with what it moved to the Trash
/// given to the guard that empties it again.
fn removed(
    stand: &Stand,
    (scan, id): (&str, &str),
    token: &str,
    keep: &str,
    trashed: &mut Trashed,
) -> Value {
    let out = stand.keeping("whole-remove", scan, id, Some(token), Some(keep));
    assert!(out.status.success(), "{out:?}");
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
    let places = moved.iter().filter_map(|m| m["trash"].as_str());
    trashed.0.extend(places.map(PathBuf::from));
    receipt
}

/// With nothing saved, asked for by name, the project, its leftovers and its session logs go
/// to the Trash as they are, and nothing else happens: no object of Docker is touched.
#[test]
fn nothing_saved_sends_the_project_to_the_trash_and_leaves_its_docker_objects_alone() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let docked = docked();
    let plain;
    let stand = match &docked {
        Some(docked) => &docked.stand,
        None => {
            plain = Stand::new(Lab::new());
            &plain
        }
    };
    let stack = docked.as_ref().map(|docked| &docked.stack);
    let mut trashed = Trashed::new(&stand.unique);
    let [leftover, by_name, sessions] = stand.satellites();
    let (scan, id) = stand.scan(stack.is_some());
    let before = tree(&stand.project);
    let objects = stack.map(|stack| stack.left().len());
    let plan = stand.plan_keeping(&scan, &id, "none");
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    let token = plan["token"].as_str().unwrap();
    let receipt = removed(stand, (&scan, &id), token, "none", &mut trashed);
    eprintln!("receipt under --keep none: {receipt}");
    assert_eq!(
        pick(&receipt, &["done", "stopped", "keep", "archive"]),
        json!([true, null, "none", null])
    );
    assert_eq!(pick(&receipt, &["removed", "snapshots"]), json!([[], []]));
    let sources = strings(&receipt["moved"], "source");
    assert_eq!(
        sources,
        [text(&leftover), text(&sessions), text(&stand.project)]
    );
    assert!(!stand.project.exists() && !leftover.exists() && !sessions.exists());
    assert!(by_name.join("cache.bin").exists());
    let folder = trashed
        .0
        .iter()
        .find(|place| place.ends_with(&stand.name))
        .unwrap();
    assert_eq!(tree(folder), before);
    if let Some(stack) = stack {
        assert_eq!(Some(stack.left().len()), objects);
        assert!(stack.running());
        let kept = receipt["kept"].as_array().unwrap().iter();
        let kept = kept.filter(|stay| stay["reason"] == NO_SNAPSHOT).count();
        assert_eq!(kept, 3 + stack.volumes.len(), "{receipt}");
    }
}

/// An export made with the project at rest stands in for the snapshot: the file is read whole,
/// the project is looked at once more, and then everything goes as under the archive.
#[test]
fn a_proven_export_stands_in_and_the_whole_project_goes() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let docked = docked();
    let plain;
    let stand = match &docked {
        Some(docked) => &docked.stand,
        None => {
            let Some((lab, _)) = Lab::with_restic() else {
                return;
            };
            plain = Stand::new(lab);
            &plain
        }
    };
    let stack = docked.as_ref().map(|docked| &docked.stack);
    let mut trashed = Trashed::new(&stand.unique);
    // The export reads the volumes at rest.
    if let Some(stack) = stack {
        assert!(docker(&["stop", &stack.container]).is_some());
    }
    let (scan, id) = stand.scan(stack.is_some());
    let before = tree(&stand.project);
    let plan = stand.plan(&scan, &id);
    let volumes = stack.map(|stack| stack.volumes.clone()).unwrap_or_default();
    let made = export(
        stand,
        &stand.project,
        &plan["archive"]["excluded"],
        &volumes,
    );
    let file = made["file"].as_str().unwrap();
    let keep = format!("export:{file}");
    let standing = stand.plan_keeping(&scan, &id, &keep);
    assert_eq!(standing["blockers"], json!([]), "{standing}");
    let token = standing["token"].as_str().unwrap();
    let receipt = removed(stand, (&scan, &id), token, &keep, &mut trashed);
    eprintln!("receipt under --keep export: {receipt}");
    assert_eq!(
        pick(&receipt, &["done", "stopped", "keep"]),
        json!([true, null, "export"])
    );
    assert_eq!(receipt["export"]["sha256"], made["sha256"]);
    assert!(!stand.project.exists());
    let folder = trashed
        .0
        .iter()
        .find(|place| place.ends_with(&stand.name))
        .unwrap();
    assert_eq!(tree(folder), before);
    if let Some(stack) = stack {
        let gone = kinds(&receipt["removed"]);
        assert!(
            gone.contains(&("container", stack.container.as_str())),
            "{receipt}"
        );
        for volume in &stack.volumes {
            assert!(gone.contains(&("volume", volume.as_str())), "{receipt}");
        }
        assert_eq!(stack.left(), [stack.external.as_str()]);
    }
}

/// A container that runs in the plan and mounts no volume the export holds is stopped and
/// removed by the run: the second look refuses only what changed since the plan.
#[test]
fn a_running_container_of_an_export_without_its_volumes_goes_with_the_project() {
    let _turn = ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(docked) = docked() else {
        return;
    };
    let (stand, stack) = (&docked.stand, &docked.stack);
    let mut trashed = Trashed::new(&stand.unique);
    let (scan, id) = stand.scan(true);
    let plan = stand.plan(&scan, &id);
    let made = export(stand, &stand.project, &plan["archive"]["excluded"], &[]);
    let keep = format!("export:{}", made["file"].as_str().unwrap());
    assert!(stack.running());
    let standing = stand.plan_keeping(&scan, &id, &keep);
    assert_eq!(standing["blockers"], json!([]), "{standing}");
    let token = standing["token"].as_str().unwrap();
    let receipt = removed(stand, (&scan, &id), token, &keep, &mut trashed);
    eprintln!("receipt with a running container: {receipt}");
    assert_eq!(pick(&receipt, &["done", "stopped"]), json!([true, null]));
    let gone = kinds(&receipt["removed"]);
    assert!(
        gone.contains(&("container", stack.container.as_str())),
        "{receipt}"
    );
    // The volumes the export does not hold stay where they are.
    for volume in &stack.volumes {
        assert!(stack.left().contains(&volume.as_str()), "{volume}");
    }
}

/// Without a snapshot a linked checkout goes to the Trash by the path on the disk, and every
/// check is of that folder. One that Git spells in other letters than the disk does is
/// refused by the plan, so the run never stops halfway at it.
#[test]
fn a_checkout_git_spells_otherwise_than_the_disk_blocks_a_plan_without_a_snapshot() {
    let stand = Stand::new(Lab::new());
    // Only a disk that does not tell letter case apart finds the folder so.
    let lower = stand.home.join("work");
    if !lower.exists() {
        eprintln!("диск различает регистр букв: проверка пропущена");
        return;
    }
    let checkout = lower.join(format!("{}-wt", stand.name));
    stand.git(&["worktree", "add", "-q", text(&checkout)]);
    let (scan, id) = stand.scan(false);
    let before = tree(&stand.project);
    let plan = stand.plan_keeping(&scan, &id, "none");
    assert!(plan["token"].is_null(), "{plan}");
    let blockers = plan["blockers"].as_array().unwrap();
    let misspelled = |blocker: &&Value| {
        let reason = blocker["reason"].as_str().unwrap();
        reason.contains("в Git не совпадает с её папкой на диске")
    };
    let blocker = blockers
        .iter()
        .find(misspelled)
        .expect("the checkout is refused");
    let lift = blocker["lift"].as_str().unwrap();
    assert!(
        lift.starts_with("Исправьте путь рабочей копии: git worktree repair"),
        "{lift}"
    );
    assert_eq!(tree(&stand.project), before);
    assert!(
        stand
            .home
            .join("Work")
            .join(format!("{}-wt", stand.name))
            .is_dir()
    );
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
    let mut trashed = Trashed::new(&stand.unique);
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
    if unsafe { libc::getuid() } == 0 {
        eprintln!("as root every file can be read: skipped");
        return;
    }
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

/// A plan with what other manifests mention and one that cannot be read has a token that the
/// same look gives again, and the removal it stands for is carried out.
#[test]
fn a_plan_with_mentions_and_an_unread_manifest_is_confirmed_and_carried_out() {
    let stand = Stand::new(Lab::new());
    let other = stand.home.join("Work/other");
    let [compose, gems] = manifests(&other, &["compose.yaml", "Gemfile"])
        .try_into()
        .unwrap();
    let (scan, id) = stand.scan(false);
    let mount = format!(
        "services:\n  web:\n    volumes:\n      - ../{}:/var/www\n",
        stand.name
    );
    fs::write(&compose, mount).unwrap();
    let root = unsafe { libc::getuid() } == 0;
    if !root {
        fs::set_permissions(&gems, fs::Permissions::from_mode(0o000)).unwrap();
    }
    let plan = stand.plan_keeping(&scan, &id, "none");
    let again = stand.plan_keeping(&scan, &id, "none");
    assert_eq!(cautions(&plan).len(), if root { 1 } else { 2 }, "{plan}");
    let token = plan["token"].as_str().expect("a plan to confirm");
    assert_eq!(again["token"].as_str(), Some(token));
    let mut trashed = Trashed::new(&stand.unique);
    let receipt = removed(&stand, (&scan, &id), token, "none", &mut trashed);
    fs::set_permissions(&gems, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(receipt["done"], true, "{receipt}");
    assert!(!stand.project.exists());
}

/// The project's own linked checkout beside it holds copies of its manifests and goes with it:
/// it is no other project, its manifests are not searched and mention nothing.
#[test]
fn the_project_s_own_linked_checkout_is_not_searched_as_another_project() {
    let stand = Stand::new(Lab::new());
    let (scan, id) = stand.scan(false);
    let alone = stand.plan_keeping(&scan, &id, "none");
    let checkout = stand.home.join("Work").join(format!("{}-wt", stand.name));
    stand.git(&["worktree", "add", "-q", text(&checkout)]);
    let mount = format!(
        "services:\n  web:\n    volumes:\n      - ../{}:/srv\n",
        stand.name
    );
    fs::write(checkout.join("compose.yaml"), mount).unwrap();
    let (scan, id) = stand.scan(false);
    let plan = stand.plan_keeping(&scan, &id, "none");
    assert_eq!(plan["cautions"], json!([]), "{plan}");
    assert_eq!(
        plan["checked"]["manifests"], alone["checked"]["manifests"],
        "{plan}"
    );
}

/// Every leftover named after the project is a step of the plan, in the order of its path,
/// however many there are.
#[test]
fn every_leftover_is_a_step_of_the_plan_in_the_order_of_its_path() {
    let stand = Stand::new(Lab::new());
    let caches = stand.home.join("Library/Caches");
    for n in 0..45 {
        let leftover = caches.join(format!("dev.qtclean.{}.{n:02}", stand.unique));
        fs::create_dir_all(&leftover).unwrap();
        fs::write(leftover.join("cache.bin"), vec![1; 1_000 * (n + 1)]).unwrap();
    }
    let (scan, id) = stand.scan(false);
    let plan = stand.plan_keeping(&scan, &id, "none");
    let steps = plan["steps"].as_array().unwrap().iter();
    let leftovers = steps.filter(|step| step["kind"] == "leftover");
    let paths: Vec<&str> = leftovers
        .map(|step| step["path"].as_str().unwrap())
        .collect();
    let mut sorted = paths.clone();
    sorted.sort();
    assert_eq!(paths.len(), 45, "{plan}");
    assert_eq!(paths, sorted);
}

/// A size the inventory measured only in part stays so in the plan: a session log's, a
/// folder's that the snapshot leaves out.
#[test]
fn a_size_measured_in_part_stays_so_in_the_plan() {
    let stand = Stand::new(Lab::new());
    let [_, _, sessions] = stand.satellites();
    let (scan, id) = stand.scan(false);
    let saved = stand.app().join("last.json");
    let mut report: Value = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
    let modules = stand.project.join("node_modules");
    for finding in report["findings"].as_array_mut().unwrap() {
        let path = finding["path"].as_str().map(PathBuf::from);
        if path.as_deref() == Some(&sessions) || path.as_deref() == Some(&modules) {
            finding["partial"] = json!(true);
        }
    }
    fs::write(&saved, report.to_string()).unwrap();
    let plan = stand.plan_keeping(&scan, &id, "none");
    let steps = plan["steps"].as_array().unwrap().iter();
    let mut logs = steps.filter(|step| step["path"].as_str() == Some(text(&sessions)));
    assert_eq!(
        logs.next().expect("the log's step")["partial"],
        true,
        "{plan}"
    );
    let excluded = plan["archive"]["excluded"].as_array().unwrap().iter();
    let mut excluded = excluded.filter(|e| e["path"].as_str() == Some(text(&modules)));
    assert_eq!(
        excluded.next().expect("node_modules")["partial"],
        true,
        "{plan}"
    );
}

/// The agent's request for a whole removal shows the owner what other manifests mention and
/// how far they were searched, beside what Git holds only here.
#[test]
fn the_agent_s_request_shows_the_owner_what_other_manifests_mention() {
    // The agent asks for the snapshot into the archive: without restic nothing is asked.
    let Some((lab, _)) = Lab::with_restic() else {
        eprintln!("ПРОПУЩЕНО: запрос агента к владельцу не проверен, restic не установлен");
        return;
    };
    lab.setup();
    let stand = Stand::new(lab);
    let other = stand.home.join("Work/other");
    let [compose] = manifests(&other, &["compose.yaml"]).try_into().unwrap();
    let mount = format!(
        "services:\n  web:\n    volumes:\n      - ../{}:/var/www\n",
        stand.name
    );
    fs::write(&compose, mount).unwrap();
    let (scan, id) = stand.scan(false);
    let mut trashed = Trashed::new(&stand.unique);
    let mut desk = stand.desk("full", &scan, &id);
    let owner = app_allows(stand.app(), true);
    let receipt = desk
        .call("retire", json!({"apply": true, "reason": "закрыт"}))
        .unwrap();
    let moved = receipt["moved"].as_array().cloned().unwrap_or_default();
    trashed.0.extend(
        moved
            .iter()
            .filter_map(|m| m["trash"].as_str())
            .map(PathBuf::from),
    );
    let asked = owner.join().unwrap();
    let cautions = asked["cautions"].as_array().unwrap().iter();
    let cautions: Vec<&str> = cautions.map(|caution| caution.as_str().unwrap()).collect();
    let mention = format!("В {} упоминается путь к этому проекту:", text(&compose));
    assert!(
        cautions.iter().any(|c| c.starts_with(&mention)),
        "{cautions:?}"
    );
    assert!(
        cautions
            .iter()
            .any(|c| c.starts_with("Зависимости: просмотрено ")),
        "{cautions:?}"
    );
    assert!(cautions[0].starts_with("Git: "), "{cautions:?}");
}

/// What the removal itself stands on, the app's folder with the inventory, the archive and the
/// folder of records and exports, blocks the plan when it lies inside the project: it would go
/// to the Trash with the folder. Where all of it lies outside, it blocks nothing.
#[test]
fn the_app_s_folder_the_archive_or_the_records_inside_the_project_block_the_plan() {
    let stand = Stand::new(Lab::new());
    let (scan, id) = stand.scan(false);
    let inside = stand.project.join("kept");
    let plan = |app: &Path, settings: Option<(&str, Value)>| {
        fs::create_dir_all(app).unwrap();
        fs::copy(stand.app().join("last.json"), app.join("last.json")).unwrap();
        if let Some((file, value)) = settings {
            fs::write(app.join(file), value.to_string()).unwrap();
        }
        let report = app.join("last.json");
        let mut args = vec!["whole-plan", "--report", text(&report), "--scan", &scan];
        args.extend(["--project", &id, "--config", text(app), "--keep", "none"]);
        let mut engine = std::process::Command::new(env!("CARGO_BIN_EXE_qtclean"));
        let out = engine
            .env("HOME", &stand.home)
            .args(&args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let blocked = |plan: &Value| {
        let blocker = "Хранилище архива или папка QtClean лежит внутри папки проекта";
        reasons(plan)
            .iter()
            .any(|reason| reason.starts_with(blocker))
            && plan["token"].is_null()
    };
    let outside = stand.plan_keeping(&scan, &id, "none");
    assert!(
        !blocked(&outside) && outside["token"].is_string(),
        "{outside}"
    );
    let app = plan(&inside.join("app"), None);
    let repo = json!({"repo": inside.join("archive"), "password": "none"});
    let archive = plan(&stand.lab.path("archived"), Some(("vault.json", repo)));
    let folder = json!({"folder": inside.join("records")});
    let records = plan(
        &stand.lab.path("recorded"),
        Some(("records-settings.json", folder)),
    );
    let inside = [
        ("app's folder", app),
        ("archive", archive),
        ("records", records),
    ];
    let unblocked: Vec<&str> = inside
        .iter()
        .filter(|(_, plan)| !blocked(plan))
        .map(|(what, _)| *what)
        .collect();
    assert!(
        unblocked.is_empty(),
        "not blocked inside the project: {unblocked:?}"
    );
}
