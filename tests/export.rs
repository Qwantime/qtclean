//! Exporting a project into one file under a password and bringing it back, against the real
//! restic: the file and its note are all an export leaves, the password reaches no other
//! program's arguments and no file, and a refusal, a wrong password or a stop leaves every
//! folder as it was. The engine runs with a home folder of the lab's own, except in the volume
//! test, which needs the real Docker settings and uses two throwaway volumes of its own.
#![cfg(unix)]
mod lab;
use lab::{Lab, pick, project, text, tree};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

const PASSWORD: &str = "harbor-export-7Q2xZ";
/// Left out of the export: a dependency folder that an install brings back.
const EXCLUDED: &str = "node_modules";

/// The engine with the lab's restic cache, and with a home folder of the lab's own unless it
/// must reach Docker.
fn engine(lab: &Lab, args: &[&str], docker: bool) -> Command {
    let mut command = lab.tool(env!("CARGO_BIN_EXE_qtclean"));
    command.arg("vault").args(args);
    if !docker {
        let home = lab.path("home");
        fs::create_dir_all(&home).unwrap();
        command.env("HOME", home);
    }
    command
}
fn started(mut command: Command, input: &str) -> Child {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child
}
fn run(lab: &Lab, args: &[&str], input: &str) -> Output {
    started(engine(lab, args, false), input)
        .wait_with_output()
        .unwrap()
}
/// The document of a command that succeeded. Whatever it wrote beside it is progress.
fn succeeded(out: Output) -> Value {
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    for line in said.lines() {
        let step: Value = serde_json::from_str(line).unwrap();
        assert!(
            step["progress"].is_string() && step["bytes_done"].is_u64(),
            "{line}"
        );
    }
    serde_json::from_slice(&out.stdout).unwrap()
}
/// The reason of a refusal, its last line: a refused command prints no document, and what
/// it wrote before the reason is progress.
fn refused(out: Output) -> String {
    assert!(!out.status.success() && out.stdout.is_empty());
    let said = String::from_utf8(out.stderr).unwrap();
    let mut lines: Vec<&str> = said.trim().lines().collect();
    let reason = lines.pop().unwrap_or_default().to_owned();
    for line in lines {
        let step: Value = serde_json::from_str(line).unwrap();
        assert!(step["progress"].is_string(), "{line}");
    }
    reason
}
fn listed(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The project `harbor` and an empty folder to export into.
fn prepared(lab: &Lab) -> (PathBuf, PathBuf) {
    let (source, out) = (lab.path("harbor"), lab.path("exports"));
    project(&source);
    fs::create_dir_all(&out).unwrap();
    (source, out)
}
fn exporting<'a>(source: &'a Path, out: &'a Path, config: &'a Path) -> Vec<&'a str> {
    let mut args = vec![
        "export",
        "--config",
        text(config),
        "--project",
        text(source),
    ];
    args.extend(["--to", text(out), "--exclude", EXCLUDED]);
    args
}
fn exported(lab: &Lab, source: &Path, out: &Path) -> Value {
    let app = lab.path("app");
    let args = exporting(source, out, &app);
    succeeded(run(lab, &args, &format!("{PASSWORD}\n")))
}
fn importing<'a>(file: &'a str, to: &'a Path) -> Vec<&'a str> {
    vec!["import", "--file", file, "--to", text(to)]
}
/// What the project holds that the export keeps.
fn kept(source: &Path) -> std::collections::BTreeMap<PathBuf, String> {
    let mut kept = tree(source);
    kept.retain(|path, _| !path.starts_with(EXCLUDED));
    kept
}
fn git(root: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    command.current_dir(root).args(["-c", "user.name=t", "-c"]);
    command.args(["user.email=t@example.invalid"]).args(args);
    command.env("GIT_CONFIG_GLOBAL", "/dev/null");
    command.env("GIT_CONFIG_NOSYSTEM", "1");
    assert!(command.output().unwrap().status.success(), "git {args:?}");
}
fn hex(bytes: &[u8]) -> String {
    qtclean::model::hex(Sha256::digest(bytes))
}

#[test]
fn a_project_exports_into_one_file_with_a_note_beside_it() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    git(&source, &["init", "-q", "-b", "main"]);
    git(&source, &["add", "src"]);
    git(&source, &["commit", "-q", "-m", "one"]);
    let receipt = exported(&lab, &source, &out);
    let file = PathBuf::from(receipt["file"].as_str().unwrap());
    let note = PathBuf::from(receipt["note"].as_str().unwrap());
    let name = file.file_name().unwrap().to_str().unwrap();
    assert!(
        name.starts_with("harbor-20") && name.ends_with(".qtclean.tar"),
        "{name}"
    );
    assert_eq!(note, file.with_extension("md"));
    // One file and its note, nothing else: no work folder and no temporary name.
    assert_eq!(listed(&out), [name.replace(".tar", ".md"), name.into()]);

    // The manifest comes first and in the clear, the repository's files follow.
    let mut archive = tar::Archive::new(fs::File::open(&file).unwrap());
    let mut entries = archive.entries().unwrap();
    let mut first = entries.next().unwrap().unwrap();
    assert_eq!(first.path().unwrap(), Path::new("export.json"));
    let manifest: Value = serde_json::from_reader(&mut first).unwrap();
    drop(first);
    let rest: Vec<PathBuf> = entries
        .map(|entry| entry.unwrap().path().unwrap().into_owned())
        .collect();
    assert_eq!(rest[0], Path::new("config"));
    let layout = ["config", "keys", "snapshots", "index", "locks", "data"];
    for path in &rest {
        let top = path.components().next().unwrap().as_os_str();
        assert!(layout.iter().any(|known| top == *known), "{path:?}");
    }
    assert_eq!(
        pick(&manifest, &["format", "project", "root", "bytes", "stamp"]),
        json!([
            1,
            "harbor",
            text(&source),
            receipt["saved"],
            receipt["stamp"]
        ])
    );
    assert_eq!(manifest["snapshots"], receipt["snapshots"]);
    assert_eq!(
        pick(&manifest["snapshots"][0], &["kind", "name"]),
        json!(["folder", "harbor"])
    );
    assert_eq!(receipt["snapshots"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["excluded"], json!([text(&source.join(EXCLUDED))]));
    // The Git digests the whole-project plan seals.
    for digest in ["refs", "tree"] {
        let digest = manifest["git"][digest].as_str().unwrap();
        assert!(digest.len() == 64, "{manifest}");
    }
    assert!(manifest["tool"].as_str().unwrap().starts_with("qtclean "));
    assert!(manifest["restic"].is_string());

    // The receipt's SHA-256 and size are the file's, and the note records the same SHA-256.
    let bytes = fs::read(&file).unwrap();
    assert_eq!(receipt["sha256"], hex(&bytes));
    assert_eq!(receipt["bytes"], json!(bytes.len()));
    let text = fs::read_to_string(&note).unwrap();
    let line = format!("SHA-256: {}", receipt["sha256"].as_str().unwrap());
    assert!(text.lines().any(|said| said == line), "{text}");
    for said in [
        "Развернуть из файла",
        "tar -xf",
        "restic -r",
        "нигде не хранится",
        EXCLUDED,
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    // The note tells about the project and keeps its files to itself.
    for content in ["data.bin", "access.log", "page.tsx", "текст"] {
        assert!(!text.contains(content), "{content}: {text}");
    }
    eprintln!("{receipt}\n\n{text}");
}

#[test]
fn an_export_comes_back_into_a_new_folder_with_everything_but_what_was_left_out() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let receipt = exported(&lab, &source, &out);
    let file = receipt["file"].as_str().unwrap();

    // The list needs no password and shows the manifest.
    let shown = succeeded(run(&lab, &["import", "--file", file, "--list"], ""));
    assert_eq!(
        pick(&shown, &["format", "project", "snapshots", "stamp"]),
        json!([1, "harbor", receipt["snapshots"], receipt["stamp"]])
    );

    let (back, target) = (lab.path("back"), lab.path("back/harbor"));
    fs::create_dir_all(&back).unwrap();
    let typed = format!("{PASSWORD}\n");
    let done = succeeded(run(&lab, &importing(file, &target), &typed));
    assert_eq!(
        pick(&done, &["restored", "bytes", "volumes"]),
        json!([text(&target), receipt["saved"], []])
    );
    assert!(done["files"].as_u64() > Some(0), "{done}");
    assert_eq!(tree(&target), kept(&source));
    assert!(!target.join(EXCLUDED).exists());
    // Nothing else appeared beside it, and the file is as it was.
    assert_eq!(listed(&back), ["harbor"]);
    assert_eq!(hex(&fs::read(file).unwrap()), receipt["sha256"]);

    // A folder that holds anything is refused, an empty one is taken.
    let full = refused(run(&lab, &importing(file, &target), &typed));
    assert!(full.contains("не пуста"), "{full}");
    let empty = lab.path("back/empty");
    fs::create_dir(&empty).unwrap();
    succeeded(run(&lab, &importing(file, &empty), &typed));
    assert_eq!(tree(&empty), kept(&source));
    assert_eq!(listed(&back), ["empty", "harbor"]);
}

#[test]
fn a_wrong_password_is_told_in_one_sentence_and_nothing_unpacked_is_left() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let receipt = exported(&lab, &source, &out);
    let file = receipt["file"].as_str().unwrap();
    let back = lab.path("back");
    fs::create_dir_all(&back).unwrap();
    let target = back.join("harbor");
    let args = importing(file, &target);
    for typed in ["wrong-password-123\n", "short\n"] {
        let wrong = refused(run(&lab, &args, typed));
        assert_eq!(wrong, "Пароль не подходит к этому файлу выгрузки.");
        assert!(listed(&back).is_empty());
    }
    let none = refused(run(&lab, &args, ""));
    assert!(none.contains("пароль"), "{none}");
    assert!(listed(&back).is_empty());
}

/// Every command line on this computer, read every few milliseconds until `done` is raised.
fn watch(done: &AtomicBool) -> Vec<String> {
    let mut seen = Vec::new();
    while !done.load(Ordering::Relaxed) {
        let listed = Command::new("ps")
            .args(["-A", "-ww", "-o", "args="])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        seen.extend(listed.lines().map(str::to_owned));
        thread::sleep(Duration::from_millis(5));
    }
    seen
}
/// Runs the command while every command line is watched, and returns its output with every
/// line seen that names a work folder of the engine or holds the password.
fn watched(command: Command, input: &str) -> (Output, Vec<String>) {
    let done = AtomicBool::new(false);
    let (out, seen) = thread::scope(|scope| {
        let seen = scope.spawn(|| watch(&done));
        let out = started(command, input).wait_with_output().unwrap();
        done.store(true, Ordering::Relaxed);
        (out, seen.join().unwrap())
    });
    let marked = |line: &String| line.contains(".qtclean-") || line.contains(PASSWORD);
    (out, seen.into_iter().filter(marked).collect())
}

#[test]
fn the_password_reaches_no_argument_list_no_progress_line_and_no_file() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let typed = format!("{PASSWORD}\n");
    let app = lab.path("app");
    let command = engine(&lab, &exporting(&source, &out, &app), false);
    let (exported, mut seen) = watched(command, &typed);
    let shown = [exported.stdout.clone(), exported.stderr.clone()];
    let receipt = succeeded(exported);
    let file = receipt["file"].as_str().unwrap();
    let back = lab.path("back");
    fs::create_dir_all(&back).unwrap();
    let command = engine(&lab, &importing(file, &back.join("harbor")), false);
    let (imported, also) = watched(command, &typed);
    let shown = [
        &shown[..],
        &[imported.stdout.clone(), imported.stderr.clone()],
    ]
    .concat();
    succeeded(imported);
    seen.extend(also);

    // restic ran in both work folders while the lists were read, and never with the password.
    for work in [".qtclean-export-", ".qtclean-import-"] {
        let ran = |line: &String| line.contains("restic") && line.contains(work);
        assert!(seen.iter().any(ran), "{work}: {seen:?}");
    }
    assert!(!seen.iter().any(|line| line.contains(PASSWORD)), "{seen:?}");
    for said in shown {
        assert!(!String::from_utf8_lossy(&said).contains(PASSWORD));
    }
    let password = PASSWORD.as_bytes();
    for entry in walkdir::WalkDir::new(&out).into_iter().map(Result::unwrap) {
        if entry.file_type().is_file() {
            let held = fs::read(entry.path()).unwrap();
            let found = held.windows(password.len()).any(|part| part == password);
            assert!(!found, "{}", entry.path().display());
        }
    }
}

/// Runs an export and asks it to stop as soon as it announces `stage`. The engine is held
/// still while the request arrives, so it cannot finish in the meantime.
fn stopped_at(lab: &Lab, args: &[&str], stage: &str) -> String {
    let mut child = started(engine(lab, args, false), &format!("{PASSWORD}\n"));
    let pid = child.id() as i32;
    let errors = BufReader::new(child.stderr.take().unwrap());
    let (mut asked, mut said) = (false, Vec::new());
    for line in errors.lines().map(Result::unwrap) {
        if !asked && line.contains(&format!("\"progress\":\"{stage}\"")) {
            // SAFETY: signals only the engine this test started.
            unsafe {
                libc::kill(pid, libc::SIGSTOP);
                libc::kill(pid, libc::SIGTERM);
                libc::kill(pid, libc::SIGCONT);
            }
            asked = true;
        }
        said.push(line);
    }
    let mut rest = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut rest)
        .unwrap();
    let status = child.wait().unwrap();
    assert!(asked, "{stage} never came: {said:?}");
    assert!(!status.success() && rest.is_empty(), "{stage}: {rest}");
    said.pop().unwrap_or_default()
}

#[test]
fn a_refused_or_stopped_export_leaves_the_folder_as_it_was() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    // Enough data that packing and checking it take a while.
    let noise = (0u32..8_000_000).map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8);
    fs::write(source.join("large.bin"), noise.collect::<Vec<u8>>()).unwrap();
    fs::write(out.join("earlier.txt"), "kept").unwrap();
    let inside = source.join("exports");
    fs::create_dir(&inside).unwrap();
    let (project, before) = (tree(&source), tree(&out));
    let app = lab.path("app");
    let args = exporting(&source, &out, &app);
    let typed = format!("{PASSWORD}\n");

    // Refused before the app's folder is read, so the lab's own runner serves.
    let inside_args = ["export", "--project", text(&source), "--to", text(&inside)];
    let within = lab.refused(&inside_args, &typed);
    assert!(within.contains("внутри папки проекта"), "{within}");
    let short = refused(run(&lab, &args, "elevenchars\n"));
    assert!(short.contains("не короче 12 символов"), "{short}");
    // The free space the engine reads is lowered to a kilobyte.
    let mut tight = engine(&lab, &args, false);
    tight.env("QTCLEAN_EXPORT_ROOM", "1000");
    let room = refused(started(tight, &typed).wait_with_output().unwrap());
    assert!(
        room.contains("не хватает места") && room.contains("Недостаёт"),
        "{room}"
    );
    if unsafe { libc::getuid() } != 0 {
        fs::set_permissions(&out, fs::Permissions::from_mode(0o555)).unwrap();
        let locked = refused(run(&lab, &args, &typed));
        fs::set_permissions(&out, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(locked.contains("недоступна для записи"), "{locked}");
    }
    assert_eq!(
        (tree(&source), tree(&out)),
        (project.clone(), before.clone())
    );

    for stage in ["init", "backup", "prove", "pack", "check"] {
        let last = stopped_at(&lab, &args, stage);
        assert!(last.contains("Операция прервана"), "{stage}: {last}");
        assert_eq!(tree(&out), before, "{stage}");
    }
    assert_eq!(tree(&source), project);
    // The same export runs to its end once nothing stops it.
    let whole = succeeded(run(&lab, &args, &typed));
    assert_eq!(listed(&out).len(), 3, "{whole}");
}

/// Entries of a tar: a name, a kind, and the content or the target of a link.
type Entries<'a> = Vec<(&'a str, tar::EntryType, &'a [u8])>;
/// The hardware id of this computer, as a work folder records it.
fn machine() -> String {
    #[cfg(target_os = "macos")]
    {
        let mut id = [0u8; 16];
        let wait = libc::timespec {
            tv_sec: 2,
            tv_nsec: 0,
        };
        assert_eq!(unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) }, 0);
        qtclean::model::hex(id)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let id = fs::read_to_string("/etc/machine-id").unwrap_or_default();
        id.trim().to_owned()
    }
}
/// A work folder as a run of `by` under process `pid` would leave it.
fn left(beside: &Path, what: &str, pid: u32, by: &str) -> PathBuf {
    let work = beside.join(format!(".qtclean-{what}-{pid}"));
    fs::create_dir_all(work.join("repo/data/0f")).unwrap();
    fs::write(work.join("machine"), by).unwrap();
    fs::write(work.join("repo/config"), "x").unwrap();
    fs::set_permissions(work.join("repo/config"), fs::Permissions::from_mode(0o400)).unwrap();
    work
}

#[test]
fn a_work_folder_a_killed_run_of_this_computer_left_goes_with_the_next_run_and_no_other() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    // No process ever has these numbers: they lie past every system's limit. This test's own
    // process runs, and its folder is another run's at work.
    let (gone, here) = (2_000_000_000u32, machine());
    let dead = left(&out, "export", gone, &here);
    // A Mac of the same name has another hardware id.
    let foreign = left(&out, "export", gone + 1, "00000000000000000000000000000000");
    let busy = left(&out, "export", std::process::id(), &here);
    let app = lab.path("app");
    let typed = format!("{PASSWORD}\n");
    let exported = run(&lab, &exporting(&source, &out, &app), &typed);
    let said = String::from_utf8_lossy(&exported.stderr).into_owned();
    let receipt = succeeded(exported);
    assert!(!dead.exists() && foreign.exists() && busy.exists());
    let warning = format!(
        "Удалена рабочая папка прерванного запуска: {}.",
        text(&dead)
    );
    assert_eq!(receipt["warnings"], json!([warning]));
    let tidy = format!("\"item\":\"{}\",", text(&dead));
    let told = said
        .lines()
        .any(|line| line.contains("\"progress\":\"tidy\"") && line.contains(&tidy));
    assert!(told, "{said}");

    // An import cleans up beside its destination the same way: a decrypted copy left by a
    // killed import does not stay hidden there.
    let back = lab.path("back");
    fs::create_dir_all(&back).unwrap();
    let copy = left(&back, "import", gone, &here);
    let file = receipt["file"].as_str().unwrap();
    let done = succeeded(run(&lab, &importing(file, &back.join("harbor")), &typed));
    assert!(!copy.exists());
    let warning = format!(
        "Удалена рабочая папка прерванного запуска: {}.",
        text(&copy)
    );
    assert_eq!(done["warnings"], json!([warning]));
    for work in [foreign, busy] {
        fs::remove_dir_all(work).unwrap();
    }
}

#[test]
fn an_import_refuses_a_link_for_a_destination_and_a_lack_of_room_before_unpacking() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let receipt = exported(&lab, &source, &out);
    let file = receipt["file"].as_str().unwrap();
    let back = lab.path("back");
    fs::create_dir_all(back.join("real")).unwrap();
    std::os::unix::fs::symlink(back.join("real"), back.join("link")).unwrap();
    let typed = format!("{PASSWORD}\n");
    let linked = refused(run(&lab, &importing(file, &back.join("link")), &typed));
    assert!(linked.contains("ссылка, а не папка"), "{linked}");
    let mut tight = engine(&lab, &importing(file, &back.join("harbor")), false);
    tight.env("QTCLEAN_EXPORT_ROOM", "1000");
    let room = refused(started(tight, &typed).wait_with_output().unwrap());
    assert!(room.contains("не хватает места"), "{room}");
    assert_eq!(listed(&back), ["link", "real"]);
    assert!(listed(&back.join("real")).is_empty());
}

#[test]
fn a_damaged_file_is_told_apart_from_a_wrong_password_where_the_note_allows() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let receipt = exported(&lab, &source, &out);
    let file = receipt["file"].as_str().unwrap();
    let back = lab.path("back");
    fs::create_dir_all(&back).unwrap();
    let target = back.join("harbor");
    let args = importing(file, &target);
    let typed = format!("{PASSWORD}\n");
    // One byte of the key changes: no key opens the repository, and the file is not the one
    // its note records.
    let mut archive = tar::Archive::new(fs::File::open(file).unwrap());
    let key = archive
        .entries()
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.path().unwrap().starts_with("keys") && entry.size() > 64);
    let at = key.unwrap().raw_file_position() as usize + 40;
    let whole = fs::read(file).unwrap();
    let mut bytes = whole.clone();
    bytes[at] ^= 0xff;
    fs::write(file, &bytes).unwrap();
    let damaged = refused(run(&lab, &args, &typed));
    assert_eq!(
        damaged,
        "Файл выгрузки повреждён: его SHA-256 не совпадает с записанным в заметке рядом с ним."
    );
    // A whole file and a wrong password: without the note neither can be told from the other.
    fs::write(file, &whole).unwrap();
    fs::remove_file(receipt["note"].as_str().unwrap()).unwrap();
    let either = refused(run(&lab, &args, "wrong-password-123\n"));
    assert_eq!(
        either,
        "Пароль не подходит к этому файлу выгрузки, или файл повреждён."
    );
    assert!(listed(&back).is_empty());
}

#[test]
fn an_import_whose_restore_fails_leaves_nothing_and_asks_for_no_cleanup() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let (source, out) = prepared(&lab);
    let receipt = exported(&lab, &source, &out);
    let file = receipt["file"].as_str().unwrap();
    // One byte of the first stored blob changes: the file unpacks and opens, and restic finds
    // the damage only when it reads what it restores.
    let mut archive = tar::Archive::new(fs::File::open(file).unwrap());
    let pack = archive
        .entries()
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.path().unwrap().starts_with("data") && entry.size() > 64);
    let at = pack.unwrap().raw_file_position() as usize + 20;
    let mut bytes = fs::read(file).unwrap();
    bytes[at] ^= 0xff;
    fs::write(file, &bytes).unwrap();
    let back = lab.path("back");
    fs::create_dir_all(&back).unwrap();
    let target = back.join("harbor");
    let failed = refused(run(
        &lab,
        &importing(file, &target),
        &format!("{PASSWORD}\n"),
    ));
    let expected = format!("Ничего не развёрнуто: папка {} не тронута.", text(&target));
    assert!(failed.ends_with(&expected), "{failed}");
    assert!(
        !failed.contains("удалите") && !failed.contains("осталась часть"),
        "{failed}"
    );
    assert!(listed(&back).is_empty());
}

/// A tar of the given entries, each written as it is, `..` and absolute names included.
fn crafted(path: &Path, entries: &[(&str, tar::EntryType, &[u8])]) {
    let mut builder = tar::Builder::new(fs::File::create(path).unwrap());
    for (name, kind, data) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(*kind);
        header.set_mode(0o600);
        let linked = matches!(kind, tar::EntryType::Symlink | tar::EntryType::Link);
        let raw = header.as_old_mut();
        raw.name[..name.len()].copy_from_slice(name.as_bytes());
        if linked {
            raw.linkname[..data.len()].copy_from_slice(data);
        }
        let content: &[u8] = if linked { b"" } else { data };
        header.set_size(content.len() as u64);
        header.set_cksum();
        builder.append(&header, content).unwrap();
    }
    builder.finish().unwrap();
}

#[test]
fn a_file_with_an_entry_out_of_place_is_refused_before_anything_is_written() {
    let Some((lab, _)) = Lab::with_restic() else {
        return;
    };
    let manifest = json!({"format": 1, "project": "harbor", "root": "/Work/harbor",
        "taken_at": 1, "stamp": "1:2:3", "git": {"refs": null, "tree": null},
        "snapshots": [{"id": "ab".repeat(32), "kind": "folder", "name": "harbor"}],
        "excluded": [], "bytes": 1, "tool": "qtclean 0.7.0", "restic": "0.19.1"})
    .to_string();
    let (back, abroad) = (lab.path("back"), lab.path("abroad"));
    fs::create_dir_all(&back).unwrap();
    let absolute = format!("{}/x", text(&abroad));
    let (file, regular) = (tar::EntryType::Regular, manifest.as_bytes());
    let cases: [(&str, Entries, &str); 6] = [
        ("climbs", vec![("../../x", file, b"out")], "вне своей папки"),
        ("near", vec![("../x", file, b"out")], "вне своей папки"),
        (
            "absolute",
            vec![(&absolute, file, b"out")],
            "вне своей папки",
        ),
        (
            "symlink",
            vec![("data/link", tar::EntryType::Symlink, b"/etc")],
            "только обычные файлы и папки",
        ),
        (
            "hardlink",
            vec![("data/hard", tar::EntryType::Link, b"config")],
            "только обычные файлы и папки",
        ),
        (
            "unnamed",
            vec![("config", file, b"{}"), ("export.json", file, regular)],
            "не файл выгрузки",
        ),
    ];
    let typed = format!("{PASSWORD}\n");
    for (name, entries, reason) in cases {
        let path = lab.path(&format!("{name}.qtclean.tar"));
        let mut all = vec![("export.json", file, regular)];
        if name == "unnamed" {
            all.clear();
        }
        all.extend(entries);
        crafted(&path, &all);
        let target = back.join("harbor");
        let args = importing(text(&path), &target);
        let refusal = refused(run(&lab, &args, &typed));
        assert!(refusal.contains(reason), "{name}: {refusal}");
        assert!(listed(&back).is_empty(), "{name}");
        assert!(!lab.path("x").exists() && !abroad.exists(), "{name}");
    }
    let unnamed = lab.path("unnamed.qtclean.tar");
    let list = refused(run(
        &lab,
        &["import", "--file", text(&unnamed), "--list"],
        "",
    ));
    assert!(list.contains("не файл выгрузки"), "{list}");
    let format = lab.path("later.qtclean.tar");
    let later = manifest.replace("\"format\":1", "\"format\":2");
    crafted(&format, &[("export.json", file, later.as_bytes())]);
    let list = refused(run(
        &lab,
        &["import", "--file", text(&format), "--list"],
        "",
    ));
    assert!(list.contains("Обновите QtClean"), "{list}");
}

/// The same engine the vault talks to: it does not follow these two variables either.
fn docker(args: &[&str]) -> Option<Output> {
    let mut command = Command::new("docker");
    command
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONTEXT");
    let out = command.args(args).output().ok()?;
    out.status.success().then_some(out)
}
struct Volumes([String; 2]);
impl Drop for Volumes {
    fn drop(&mut self) {
        docker(&["volume", "rm", "--force", &self.0[0], &self.0[1]]);
    }
}

#[test]
fn a_docker_volume_is_exported_and_comes_back_into_a_new_volume() {
    let Some((lab, restic)) = Lab::with_restic() else {
        return;
    };
    if docker(&["version", "--format", "{{.Server.Version}}"]).is_none() {
        eprintln!("Docker недоступен: проверка пропущена");
        return;
    }
    let (repo, seed, source) = (lab.setup(), lab.path("seed"), lab.path("shop"));
    project(&seed);
    fs::create_dir_all(source.join("src")).unwrap();
    fs::write(source.join("src/main.rs"), "fn main() {}").unwrap();
    let unique = lab
        .path("")
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    let volume = format!("qtclean-export-test{unique}");
    let volumes = Volumes([volume.clone(), format!("{volume}-copy")]);
    let copy = &volumes.0[1];

    // The volume is filled from a stream saved by hand into the lab's archive.
    let mut stream = tar::Builder::new(Vec::new());
    stream.follow_symlinks(false);
    stream.append_dir_all(".", &seed).unwrap();
    let file = format!("/docker-volumes/{volume}.tar");
    let mut args = vec!["--repo", &repo, "--insecure-no-password", "--quiet"];
    args.extend(["backup", "--stdin", "--stdin-filename", &file]);
    assert!(lab.by_hand(&restic, &args, &stream.into_inner().unwrap()));
    let old = lab.done(&["snapshots"])[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let filled = lab.done(&["restore", "--snapshot", &old, "--volume", &volume]);
    let image = filled["helper_image"]["image"].as_str().unwrap();

    let (out, typed) = (lab.path("exports"), format!("{PASSWORD}\n"));
    fs::create_dir_all(&out).unwrap();
    let app = lab.path("app");
    let mut args = vec!["export", "--config", text(&app)];
    args.extend(["--project", text(&source), "--to", text(&out)]);
    args.extend(["--volume", &volume]);
    let receipt = succeeded(
        started(engine(&lab, &args, true), &typed)
            .wait_with_output()
            .unwrap(),
    );
    let kinds = receipt["snapshots"].as_array().unwrap().iter();
    let kinds: Vec<Value> = kinds.map(|part| pick(part, &["kind", "name"])).collect();
    assert_eq!(
        kinds,
        [json!(["folder", "shop"]), json!(["volume", &volume])]
    );

    let (back, target) = (lab.path("back"), lab.path("back/shop"));
    fs::create_dir_all(&back).unwrap();
    let file = receipt["file"].as_str().unwrap();
    let onto = format!("{volume}={copy}");
    let mut args = importing(file, &target);
    args.extend(["--volume", &onto]);
    let done = succeeded(
        started(engine(&lab, &args, true), &typed)
            .wait_with_output()
            .unwrap(),
    );
    assert_eq!(done["volumes"], json!([copy]));
    assert_eq!(tree(&target), tree(&source));

    // The new volume holds what the first one holds: names, modes, sizes and SHA-256.
    let held = |name: &str| {
        let mount = format!("{name}:/v:ro");
        let list = "cd /v && find . -exec stat -c '%n %a %s %F' {} + | sort \
                    && find . -type f -exec sha256sum {} + | sort";
        let mut args = vec!["run", "--rm", "--pull", "never", "--network", "none"];
        args.extend(["--user", "0:0", "--volume", &mount, "--entrypoint", "sh"]);
        args.extend([image, "-c", list]);
        String::from_utf8(docker(&args).unwrap().stdout).unwrap()
    };
    let first = held(&volume);
    assert!(first.contains("data.bin"), "{first}");
    assert_eq!(held(copy), first);
    // An unknown volume of the export is refused before anything is unpacked.
    let other = lab.path("back/other");
    let mut args = importing(file, &other);
    args.extend(["--volume", "missing=elsewhere"]);
    let unknown = refused(
        started(engine(&lab, &args, true), &typed)
            .wait_with_output()
            .unwrap(),
    );
    assert!(unknown.contains("нет тома missing"), "{unknown}");
    assert_eq!(listed(&back), ["shop"]);

    // No helper container outlives its command.
    let left = docker(&[
        "ps",
        "--all",
        "--quiet",
        "--filter",
        "label=dev.qtclean.vault",
    ]);
    assert_eq!(String::from_utf8_lossy(&left.unwrap().stdout).trim(), "");
}
