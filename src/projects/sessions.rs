//! Whose an agent's session log is. Claude Code names a folder of logs after the working folder
//! with every character that is not an ASCII letter or digit turned into `-`, so different
//! working folders share one folder of logs: `~/Work/harbor/x` and `~/Work/harbor-x`, `my_app`
//! and `my-app`, any two Cyrillic names of one length side by side. The folder alone does not
//! say whose a log is; the working folder written at the head of each log does.

use super::scope::{Project, Snapshot};
use crate::{disk, projects::prompt::plain, timeline};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// A log names its working folder within this many bytes of its head, or it is not read.
const HEAD: usize = 256 * 1024;
/// The head is read a piece at a time: a log that names its folder early costs one read.
const PIECE: usize = 16 * 1024;
/// A folder of logs is listed this far at most.
const LISTED: usize = 4096;
/// A folder of logs is mixed when one of the heads of its newest logs, at most this many,
/// names a working folder that is not the project's.
const MIXED: usize = 400;
const FIELD: &[u8] = br#""cwd":""#;

/// The working folder a log names at its head: the first `"cwd"` field within its first
/// 256 KiB. The conversation itself is not interpreted.
pub(crate) fn working_folder(log: &Path) -> Option<PathBuf> {
    let mut file = fs::File::open(log).ok()?;
    let (mut head, mut found) = (Vec::new(), None);
    loop {
        let before = head.len();
        let room = (HEAD - before).min(PIECE);
        (&mut file).take(room as u64).read_to_end(&mut head).ok()?;
        let ended = head.len() < before + room || head.len() >= HEAD;
        if found.is_none() {
            // The field may begin in the piece before: the search starts a field's length back.
            let from = before.saturating_sub(FIELD.len());
            let at = head[from..].windows(FIELD.len()).position(|w| w == FIELD);
            // The value is the string that begins with the field's last quote.
            found = at.map(|at| from + at + FIELD.len() - 1);
        }
        if let Some(at) = found {
            let mut value = serde_json::Deserializer::from_slice(&head[at..]).into_iter::<String>();
            match value.next() {
                Some(Ok(cwd)) => return Some(cwd.into()),
                // The value runs on into the next piece.
                Some(Err(e)) if e.is_eof() && !ended => {}
                _ => return None,
            }
        }
        if ended {
            return None;
        }
    }
}

/// The places whose working folders are the project's own: its folder and the checkouts the
/// inventory registered to it, without what lies inside them and is another's: another
/// project, or a checkout of another repository.
pub(crate) struct Own {
    places: Vec<PathBuf>,
    inner: Vec<PathBuf>,
}
impl Own {
    pub(crate) fn of(snapshot: &Snapshot, project: &Project) -> Self {
        let checkouts = snapshot
            .linked(project)
            .filter(|(row, _)| row.rule == "git-worktree");
        let checkouts = checkouts.filter_map(|(row, _)| row.path.clone());
        let mut places = vec![project.path.clone()];
        places.extend(checkouts);
        let within = |path: &Path| places.iter().any(|place| path.starts_with(place));
        let others = snapshot
            .others(project)
            .into_iter()
            .filter(|other| within(other));
        let foreign = snapshot
            .foreign_checkouts(project)
            .filter(|path| within(path));
        Self {
            inner: others.chain(foreign).collect(),
            places,
        }
    }
    /// The working folder is the project's root, or lies under it or under one of its
    /// checkouts, and not under what is another's inside them.
    pub(crate) fn holds(&self, cwd: &Path) -> bool {
        self.places.iter().any(|place| cwd.starts_with(place))
            && !self.inner.iter().any(|other| cwd.starts_with(other))
    }
}

/// The logs that lie directly in a folder of them, newest first, at most `most`.
pub(crate) fn logs(folder: &Path, most: usize) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return vec![];
    };
    let log = |path: &Path| path.extension() == Some("jsonl".as_ref()) && disk::real_file(path);
    let paths = entries.take(LISTED).flatten().map(|entry| entry.path());
    let mut dated: Vec<(u64, PathBuf)> = paths
        .filter(|path| log(path))
        .map(|path| (timeline::changed(&path).unwrap_or(0), path))
        .collect();
    dated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    dated.into_iter().take(most).map(|(_, path)| path).collect()
}

/// Why a folder of session logs is not the project's alone.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Mixed {
    /// Another working folder's logs lie in it too, under the name Claude Code gave both.
    Other(PathBuf),
    /// A log whose head names no working folder: it may be another folder's.
    Unread(PathBuf),
    /// More logs than are read: the rest was not looked at.
    Many,
}
impl Mixed {
    /// The reason the board and the plan give. A folder under `home` is shown from it.
    pub(crate) fn said(&self, home: &Path) -> String {
        match self {
            Self::Other(cwd) => {
                let shown = match cwd.strip_prefix(home) {
                    Ok(rest) => format!("~/{}", rest.display()),
                    Err(_) => cwd.display().to_string(),
                };
                format!(
                    "В этой папке лежат и журналы другой рабочей папки ({}): Claude Code дал \
                     двум папкам одно имя. Разберите её вручную в Finder.",
                    plain(&shown, 400)
                )
            }
            Self::Unread(log) => {
                let name = log.file_name().unwrap_or_default().to_string_lossy();
                format!(
                    "В этой папке есть журнал, рабочая папка которого не прочитана ({}): он \
                     может быть журналом другой папки. Разберите её вручную в Finder.",
                    plain(&name, 200)
                )
            }
            Self::Many => format!(
                "Папка журналов проверена не вся: в ней больше {MIXED} журналов. Разберите её \
                 вручную в Finder."
            ),
        }
    }
}

/// One folder of logs as its heads read: why it is not the project's alone, if it is not,
/// and its logs that are the project's own, with their sizes.
struct Heads {
    mixed: Option<Mixed>,
    own: Vec<(PathBuf, u64)>,
}
/// Reads the heads of the newest 400 logs of a folder, each once. A folder with more logs
/// than that is mixed whatever they say: the rest was not looked at.
fn read(folder: &Path, own: &Own) -> Heads {
    let logs = logs(folder, MIXED + 1);
    let mut mixed = (logs.len() > MIXED).then_some(Mixed::Many);
    let mut ours = vec![];
    for log in logs.into_iter().take(MIXED) {
        match working_folder(&log) {
            Some(cwd) if own.holds(&cwd) => ours.push(sized(log)),
            Some(cwd) => drop(mixed.get_or_insert(Mixed::Other(cwd))),
            None => drop(mixed.get_or_insert(Mixed::Unread(log))),
        }
    }
    Heads { mixed, own: ours }
}
fn sized(log: PathBuf) -> (PathBuf, u64) {
    let bytes = fs::metadata(&log).map_or(0, |meta| meta.len());
    (log, bytes)
}
fn folder_of_logs(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// Why a folder of session logs the inventory gave to the project is not the project's
/// alone, if it is not: a head of its newest 400 logs that names another working folder or
/// none, or more logs than that.
pub(crate) fn mixed(folder: &Path, own: &Own) -> Option<Mixed> {
    folder_of_logs(folder)
        .then(|| read(folder, own).mixed)
        .flatten()
}

/// The session logs of a project as the board, the survey and the record see them.
pub(crate) struct Logs {
    /// The project's own logs with their sizes, by path: what a record is given.
    pub own: Vec<(PathBuf, u64)>,
    /// The folders of logs that are not the project's alone, with why.
    pub held: Vec<(PathBuf, Mixed)>,
}
/// Of the logs the inventory links to the project and to no other, those whose head names a
/// working folder of the project: of each folder of logs its newest 400, and of the logs it
/// links one by one the newest 400. Each head is read once, and a project is opened with
/// one small read of each of those logs at most.
pub(crate) fn of(snapshot: &Snapshot, project: &Project) -> Logs {
    let own = Own::of(snapshot, project);
    let (mut logs, mut held, mut alone) = (vec![], vec![], vec![]);
    for (row, relation) in snapshot.linked(project) {
        let Some(path) = row.path.as_deref() else {
            continue;
        };
        if relation != "session_log" || snapshot.shared(row) {
            continue;
        }
        if folder_of_logs(path) {
            let read = read(path, &own);
            held.extend(read.mixed.map(|mixed| (path.to_path_buf(), mixed)));
            logs.extend(read.own);
        } else if disk::real_file(path) && path.extension() == Some("jsonl".as_ref()) {
            alone.push((timeline::changed(path).unwrap_or(0), path.to_path_buf()));
        }
    }
    alone.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let alone = alone.into_iter().take(MIXED).map(|(_, log)| log);
    let ours = alone.filter(|log| working_folder(log).is_some_and(|cwd| own.holds(&cwd)));
    logs.extend(ours.map(sized));
    logs.sort();
    logs.dedup();
    Logs { own: logs, held }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_working_folder_is_read_from_a_bounded_head_whatever_piece_it_falls_in() {
        let temp = tempfile::tempdir().unwrap();
        let log = temp.path().join("one.jsonl");
        let line =
            |cwd: &str| format!("{{\"type\":\"user\",\"cwd\":{}}}\n", serde_json::json!(cwd));
        fs::write(&log, line("/w/гавань")).unwrap();
        assert_eq!(working_folder(&log), Some(PathBuf::from("/w/гавань")));
        // The field and its value across the border of the first piece.
        for lead in [PIECE - 3, PIECE - 9, PIECE + 1] {
            let text = format!("{}\n{}", "x".repeat(lead), line("/w/harbor"));
            fs::write(&log, text).unwrap();
            assert_eq!(
                working_folder(&log),
                Some(PathBuf::from("/w/harbor")),
                "{lead}"
            );
        }
        // Beyond the head, or a value that is not a string: no working folder.
        fs::write(&log, format!("{}\n{}", "x".repeat(HEAD), line("/w/harbor"))).unwrap();
        assert_eq!(working_folder(&log), None);
        fs::write(&log, "{\"cwd\":\"/w/unterminated").unwrap();
        assert_eq!(working_folder(&log), None);
        fs::write(&log, "{\"type\":\"summary\"}\n").unwrap();
        assert_eq!(working_folder(&log), None);
    }

    #[test]
    fn a_working_folder_is_the_project_s_own_under_its_folder_or_checkout_only() {
        let own = Own {
            places: vec!["/w/harbor".into(), "/w/harbor-wip".into()],
            inner: vec!["/w/harbor/tools".into()],
        };
        for ours in ["/w/harbor", "/w/harbor/x", "/w/harbor-wip/src"] {
            assert!(own.holds(Path::new(ours)), "{ours}");
        }
        for theirs in ["/w/harbor-x", "/w/harbor/tools", "/w/harbor/tools/a", "/w"] {
            assert!(!own.holds(Path::new(theirs)), "{theirs}");
        }
    }

    /// A checkout of another repository inside the project is that repository's, while a
    /// checkout of the project's own, wherever it lies, is the project's.
    #[test]
    fn a_checkout_of_another_repository_inside_the_project_is_not_its_own() {
        use crate::model::digest;
        use serde_json::json;
        let temp = tempfile::tempdir().unwrap();
        let id = |path: &str| digest(path.as_bytes());
        let finding = |id: &str, path: &str| {
            json!({"id": id, "rule": "git-worktree", "path": path, "action": null,
                "verdict": "review"})
        };
        let report = json!({"schema": 1, "scan_id": "s", "roots": ["/w"],
            "projects": [
                {"id": id("/w/harbor"), "path": "/w/harbor",
                    "links": [{"finding_id": "ours", "relation": "worktree"}]},
                {"id": id("/w/atlas"), "path": "/w/atlas",
                    "links": [{"finding_id": "theirs", "relation": "worktree"}]}],
            "findings": [finding("ours", "/w/harbor-wip"),
                finding("theirs", "/w/harbor/vendor/atlas-lib")]});
        let file = temp.path().join("last.json");
        fs::write(&file, report.to_string()).unwrap();
        let snapshot = Snapshot::load(&file, "s").unwrap();
        let own = Own::of(&snapshot, snapshot.project(&id("/w/harbor")).unwrap());
        assert!(own.holds(Path::new("/w/harbor/src")));
        assert!(own.holds(Path::new("/w/harbor-wip/src")));
        assert!(!own.holds(Path::new("/w/harbor/vendor/atlas-lib/src")));
    }

    /// One reading gives the record's logs and the board's holds: the project's own logs of
    /// each folder, a mixed folder held, a folder another project shares left out, and the
    /// logs linked one by one by their heads too.
    #[test]
    fn a_project_s_own_logs_and_its_held_folders_come_from_one_reading() {
        use crate::model::digest;
        use serde_json::json;
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let (root, other) = (base.join("Work/harbor"), base.join("Work/atlas"));
        let folder = |name: &str| {
            let folder = base.join(".claude/projects").join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        };
        let (ours, mixed, shared) = (folder("ours"), folder("mixed"), folder("shared"));
        let codex = base.join(".codex/sessions");
        fs::create_dir_all(&codex).unwrap();
        let line = |cwd: &Path| format!("{}\n", serde_json::json!({"type": "user", "cwd": cwd}));
        let write = |path: PathBuf, cwd: &Path| {
            fs::write(&path, line(cwd)).unwrap();
            path
        };
        let one = write(ours.join("one.jsonl"), &root.join("src"));
        let two = write(mixed.join("two.jsonl"), &root);
        write(mixed.join("three.jsonl"), &base.join("Work_harbor"));
        write(shared.join("four.jsonl"), &root);
        let five = write(codex.join("rollout-5.jsonl"), &root);
        write(codex.join("rollout-6.jsonl"), &other);
        let finding = |id: &str, path: &Path| {
            json!({"id": id, "rule": "claude-sessions", "path": path, "action": null,
                "verdict": "protected"})
        };
        let log = |id: &str| json!({"finding_id": id, "relation": "session_log"});
        let report = json!({"schema": 1, "scan_id": "s", "roots": [base.join("Work")],
            "projects": [
                {"id": digest(root.as_os_str().as_encoded_bytes()), "path": root,
                    "links": [log("ours"), log("mixed"), log("shared"), log("five"), log("six")]},
                {"id": digest(other.as_os_str().as_encoded_bytes()), "path": other,
                    "links": [log("shared")]}],
            "findings": [finding("ours", &ours), finding("mixed", &mixed),
                finding("shared", &shared), finding("five", &codex.join("rollout-5.jsonl")),
                finding("six", &codex.join("rollout-6.jsonl"))]});
        let file = base.join("last.json");
        fs::write(&file, report.to_string()).unwrap();
        let snapshot = Snapshot::load(&file, "s").unwrap();
        let project = snapshot
            .project(&digest(root.as_os_str().as_encoded_bytes()))
            .unwrap();
        let logs = of(&snapshot, project);
        let mut expected: Vec<(PathBuf, u64)> = [one, two, five]
            .into_iter()
            .map(|log| (log.clone(), fs::metadata(&log).unwrap().len()))
            .collect();
        expected.sort();
        assert_eq!(logs.own, expected);
        let held = [(mixed, Mixed::Other(base.join("Work_harbor")))];
        assert_eq!(logs.held, held);
    }

    /// The board's hold: another working folder, a head that names none, and more logs than
    /// are read each keep the folder; a folder of the project's logs alone does not.
    #[test]
    fn a_folder_of_logs_is_mixed_by_a_stranger_an_unread_head_or_its_size() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logs");
        fs::create_dir_all(&folder).unwrap();
        let own = Own {
            places: vec!["/w/harbor".into()],
            inner: vec![],
        };
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        let line = |cwd: &str| format!("{}\n", serde_json::json!({"type": "user", "cwd": cwd}));
        write("one.jsonl", &line("/w/harbor/x"));
        assert_eq!(mixed(&folder, &own), None);
        write("two.jsonl", "{\"type\":\"summary\"}\n");
        assert_eq!(
            mixed(&folder, &own),
            Some(Mixed::Unread(folder.join("two.jsonl")))
        );
        write("two.jsonl", &line("/w/harbor_x"));
        let other = Mixed::Other(PathBuf::from("/w/harbor_x"));
        assert_eq!(mixed(&folder, &own), Some(other));
        fs::remove_file(folder.join("two.jsonl")).unwrap();
        for n in 0..MIXED {
            write(&format!("n{n}.jsonl"), &line("/w/harbor"));
        }
        assert_eq!(mixed(&folder, &own), Some(Mixed::Many));
        let said = Mixed::Many.said(Path::new("/h"));
        assert_eq!(
            said,
            "Папка журналов проверена не вся: в ней больше 400 журналов. Разберите её вручную \
             в Finder."
        );
        let home = Path::new("/h");
        let other = Mixed::Other("/h/Work/гавань\u{202e}\nx".into()).said(home);
        assert!(other.contains("(~/Work/гаваньx)"), "{other}");
    }
}
