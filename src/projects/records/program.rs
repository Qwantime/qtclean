//! QtArchitect as a program: where it is, which version it is, how it is started, and what
//! each kind of its failures means for the owner.

use super::{
    Outcome,
    settings::{NAME, Settings, named, runs},
};
use crate::projects::vault::process::{self, Feed, Sink};
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// `--version` answers at once; a program that does not is shown without a version.
const VERSION: Duration = Duration::from_secs(5);
/// The usual install folders, after the home folder's `~/.cargo/bin`.
const FOLDERS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
/// What QtArchitect's own tools are found in. An app started from Finder has no shell PATH.
const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin";

/// Where to look, in turn: the settings' path, every folder of `path`, `~/.cargo/bin` and the
/// usual install folders.
fn candidates(program: Option<&Path>, path: Option<&OsStr>, home: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = program.map(Path::to_path_buf).into_iter().collect();
    let folders = path.map(|path| std::env::split_paths(path).collect::<Vec<_>>());
    let folders = folders.unwrap_or_default().into_iter();
    let usual = FOLDERS.iter().map(PathBuf::from);
    let folders = folders.chain([home.join(".cargo/bin")]).chain(usual);
    list.extend(folders.map(|folder| folder.join(NAME)));
    list
}
/// The program QtArchitect: the one `chosen` names, the environment's `QTCLEAN_ARCHITECT`,
/// alone when it is set; otherwise the first of the candidates that runs. Only a full path to
/// a file named `qt-architect` counts: a relative entry of PATH such as `.` would let the
/// current folder supply it, and a file of another name is not QtArchitect.
fn find_in(
    chosen: Option<OsString>,
    settings: &Settings,
    path: Option<OsString>,
    home: &Path,
) -> io::Result<PathBuf> {
    let usable = |path: &Path| path.is_absolute() && named(path) && runs(path);
    if let Some(chosen) = chosen.map(PathBuf::from) {
        return usable(&chosen).then_some(chosen.clone()).ok_or_else(|| {
            io::Error::other(format!(
                "Переменная QTCLEAN_ARCHITECT указывает на {}, а там нет программы \
                 qt-architect, которую можно запустить.",
                chosen.display()
            ))
        });
    }
    let list = candidates(settings.program.as_deref(), path.as_deref(), home);
    list.into_iter().find(|path| usable(path)).ok_or_else(|| {
        io::Error::other(
            "QtArchitect не найден. Соберите его командой cargo install --path \
             <папка QtArchitect> или выберите программу в настройках QtClean.",
        )
    })
}
pub(super) fn find(settings: &Settings, home: &Path) -> io::Result<PathBuf> {
    let chosen = std::env::var_os("QTCLEAN_ARCHITECT");
    find_in(chosen, settings, std::env::var_os("PATH"), home)
}

/// The version QtArchitect says it is, as `0.3.0`: `--version` must answer with a line that
/// begins with `qt-architect `. Anything else is not QtArchitect, and nothing more is run.
pub(super) fn version(program: &Path) -> io::Result<String> {
    let mut command = process::tool(program);
    command.arg("--version");
    let mut said = Vec::new();
    let mut each = |line: &[u8]| said.push(String::from_utf8_lossy(line).into_owned());
    let ended = process::run(
        command,
        Feed::Nothing,
        Sink::Lines(&mut each),
        Some(VERSION),
    );
    let first = said
        .first()
        .and_then(|line| line.strip_prefix("qt-architect "));
    let version = first.and_then(|rest| rest.split_whitespace().next());
    let version = version.filter(|_| ended.is_ok_and(|ended| ended.code == Some(0)));
    version
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Это не QtArchitect: программа ответила иначе."))
}

/// The folders QtArchitect finds its tools and the agents' programs in: the system's, the
/// home folder's `~/.local/bin`, and those of the Claude Code and Codex the engine itself would
/// start, wherever they were installed.
fn path(home: &Path, agents: Vec<PathBuf>) -> OsString {
    let mut folders: Vec<PathBuf> = std::env::split_paths(PATH).collect();
    folders.push(home.join(".local/bin"));
    for folder in agents {
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_else(|_| PATH.into())
}

/// A command that sees only what QtArchitect needs: where its tools and the agents' programs
/// lie, the home folder, the user's name by which Claude Code finds its login in the keychain,
/// the temporary folder and the language. It runs in a process group of its own, so that a
/// stop reaches whatever it started in that group.
pub(super) fn command(program: &Path, home: &Path, agents: &[PathBuf]) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    let path = if cfg!(target_os = "macos") {
        path(home, agents.to_vec())
    } else {
        std::env::var_os("PATH").unwrap_or_default()
    };
    command.env("PATH", path).env("HOME", home);
    for key in ["USER", "LOGNAME", "TMPDIR", "LANG"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// What the kind of a failure means for the owner, in one sentence. `provider` is the agent
/// QtArchitect was asked to run. The kinds `crashed`, `misplaced`, `unwritten`, `overtime`
/// and `unplaced` are the engine's own, for what QtArchitect could not say itself.
pub(super) fn said(kind: &str, provider: Option<&str>) -> &'static str {
    // Without a choice QtArchitect runs Claude Code: `claude` is its own default provider.
    let codex = provider == Some("codex");
    match kind {
        "missing" if codex => "Codex не найден: установите Codex CLI и войдите в него.",
        "missing" => "Claude Code не найден: установите его и войдите командой claude /login.",
        "login" if codex => "Войдите в Codex: codex login",
        "login" => "Войдите в Claude Code: claude /login",
        "limit" => "Лимит модели исчерпан: повторите позже или выберите другую модель.",
        "timeout" => "Модель не успела за отведённое время: повторите запись позже.",
        "agent" => "Агент остановился с ошибкой: повторите запись.",
        "schema" => "Модель ответила не по форме записки: повторите запись.",
        "unusable" => {
            "Из ответа модели записка не сложилась: повторите запись или выберите модель сильнее."
        }
        "input" => "QtArchitect не принял задание: проверьте папку проекта и папку записок.",
        "io" => "QtArchitect не смог прочитать или записать файл.",
        "cancelled" => "Запись остановлена, файл не записан.",
        "crashed" => "QtArchitect завершился, не дав ответа.",
        "misplaced" => {
            "QtArchitect записал не тот файл, о котором его просили, и записка не сохранена."
        }
        "unwritten" => "QtArchitect сообщил о записке, но не записал её.",
        "overtime" => "QtArchitect не уложился в 15 минут и остановлен, файл не записан.",
        "unplaced" => "QtClean не смог положить записку на место.",
        _ => "QtArchitect не составил записку.",
    }
}
/// The exit code QtArchitect gives a failure of this kind, and the engine its own kinds.
fn code(kind: &str) -> i32 {
    match kind {
        "missing" | "login" | "limit" | "timeout" | "agent" | "overtime" => 2,
        "schema" | "unusable" => 3,
        _ => 1,
    }
}
/// An error of QtArchitect's shape for what went wrong around it.
pub(super) fn error(kind: &str, message: &str) -> Value {
    json!({"error": {"kind": kind, "message": message}, "usage": null})
}
/// A failure as it is printed: QtArchitect's answer with the owner's sentence in `said`, and
/// QtArchitect's exit code, or the one it gives that kind.
pub(super) fn failure(mut answer: Value, code: Option<i32>, provider: Option<&str>) -> Outcome {
    let kind = answer["error"]["kind"].as_str().unwrap_or_default();
    let exit = code.filter(|code| (1..=3).contains(code));
    let exit = exit.unwrap_or_else(|| self::code(kind));
    answer["said"] = said(kind, provider).into();
    Outcome { answer, code: exit }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    fn program(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\necho 'qt-architect 0.3.0'\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn qt_architect_is_looked_for_in_the_settings_then_path_then_the_usual_folders() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let (one, two) = (temp.path().join("one"), temp.path().join("two"));
        let path = std::env::join_paths([&one, &two]).unwrap();
        let chosen = Some(Path::new("/chosen/qt-architect"));
        let list = candidates(chosen, Some(&path), &home);
        let expected = [
            PathBuf::from("/chosen/qt-architect"),
            one.join(NAME),
            two.join(NAME),
            home.join(".cargo/bin/qt-architect"),
            "/opt/homebrew/bin/qt-architect".into(),
            "/usr/local/bin/qt-architect".into(),
        ];
        assert_eq!(list, expected);
        // A file that does not run is passed over; the first that runs is taken.
        fs::create_dir_all(&one).unwrap();
        fs::write(one.join(NAME), "not a program").unwrap();
        program(&two.join(NAME));
        program(&home.join(".cargo/bin/qt-architect"));
        let settings = Settings::default();
        let found = find_in(None, &settings, Some(path.clone()), &home).unwrap();
        assert_eq!(found, two.join(NAME));
        let set = Settings {
            program: Some(home.join(".cargo/bin/qt-architect")),
            ..Settings::default()
        };
        let found = find_in(None, &set, Some(path.clone()), &home).unwrap();
        assert_eq!(Some(found), set.program);
        // The environment's choice is the only one when it is given, and the refusal says so.
        let gone = temp.path().join("gone");
        let refused = find_in(Some(gone.clone().into()), &set, Some(path), &home);
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(&format!(
            "QTCLEAN_ARCHITECT указывает на {}",
            gone.display()
        )));
        assert!(!refused.contains("cargo install"), "{refused}");
        assert_eq!(version(&two.join(NAME)).unwrap(), "0.3.0");
        assert!(version(&one.join(NAME)).is_err());
    }

    /// A file of another name is never run as QtArchitect, and one that answers otherwise is
    /// not taken for it.
    #[test]
    fn only_a_qt_architect_that_says_so_is_taken_for_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let ran = temp.path().join("ran");
        let script = |name: &str, says: &str| {
            let path = temp.path().join(name).join(NAME);
            let path = match name {
                "deploy" => temp.path().join("deploy.sh"),
                _ => path,
            };
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = format!(
                "#!/bin/sh\necho \"$@\" >> {}\necho '{says}'\n",
                ran.display()
            );
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let deploy = script("deploy", "qt-architect 0.3.0");
        let chosen = Some(deploy.clone().into_os_string());
        let refused = find_in(chosen, &Settings::default(), None, &home).unwrap_err();
        assert!(
            refused.to_string().contains("нет программы qt-architect"),
            "{refused}"
        );
        assert!(!ran.exists());
        for says in ["deploy 1.0", "qt-architects 0.3.0", "", "qt-architect"] {
            let other = script("other", says);
            let said = version(&other).unwrap_err().to_string();
            assert_eq!(
                said, "Это не QtArchitect: программа ответила иначе.",
                "{says:?}"
            );
        }
        let real = script("real", "qt-architect 0.3.0 (abc)");
        assert_eq!(version(&real).unwrap(), "0.3.0");
        let asked = fs::read_to_string(&ran).unwrap();
        assert!(asked.lines().all(|line| line == "--version"), "{asked}");
    }

    #[test]
    fn a_program_by_a_relative_path_is_never_taken_from_the_current_folder() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let bin = temp.path().canonicalize().unwrap().join("bin");
        program(&bin.join(NAME));
        // The same folder named from the current one: a relative path that does run.
        let current = std::env::current_dir().unwrap();
        let up = "../".repeat(current.components().count() - 1);
        let relative = PathBuf::from(up).join(bin.strip_prefix("/").unwrap());
        assert!(runs(&relative.join(NAME)));
        let path = std::env::join_paths([&relative]).unwrap();
        let found = find_in(None, &Settings::default(), Some(path), &home);
        assert!(!found.is_ok_and(|path| path.starts_with(temp.path())));
        let chosen = Some(relative.join(NAME).into_os_string());
        assert!(find_in(chosen, &Settings::default(), None, &home).is_err());
    }

    #[test]
    fn qt_architect_finds_the_agents_where_the_engine_would() {
        let home = Path::new("/h");
        let agents = vec![
            PathBuf::from("/h/.nvm/versions/node/v22.3.0/bin"),
            "/opt/homebrew/bin".into(),
            "relative/bin".into(),
        ];
        let path = path(home, agents);
        let folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
        let expected: Vec<PathBuf> = PATH
            .split(':')
            .map(PathBuf::from)
            .chain([
                "/h/.local/bin".into(),
                "/h/.nvm/versions/node/v22.3.0/bin".into(),
            ])
            .collect();
        assert_eq!(folders, expected);
    }

    #[test]
    fn every_kind_of_failure_has_its_own_sentence_and_code() {
        let kinds = [
            ("missing", 2),
            ("login", 2),
            ("limit", 2),
            ("timeout", 2),
            ("agent", 2),
            ("schema", 3),
            ("unusable", 3),
            ("input", 1),
            ("io", 1),
            ("cancelled", 1),
            ("crashed", 1),
            ("misplaced", 1),
            ("unwritten", 1),
            ("overtime", 2),
            ("unplaced", 1),
        ];
        let mut seen = std::collections::HashSet::new();
        for (kind, exit) in kinds {
            // A failure keeps QtArchitect's words and code; without a code, the kind's.
            let answer = json!({"error": {"kind": kind, "message": "как есть"}, "usage": null});
            let failed = failure(answer.clone(), Some(exit), None);
            assert_eq!(failed.code, exit, "{kind}");
            assert_eq!(failed.answer["error"], answer["error"]);
            assert!(seen.insert(failed.answer["said"].to_string()), "{kind}");
            assert_eq!(failure(answer, Some(101), None).code, exit, "{kind}");
        }
        let login = said("login", Some("claude"));
        assert_eq!(login, "Войдите в Claude Code: claude /login");
        assert_eq!(said("login", None), login);
        assert_eq!(said("login", Some("codex")), "Войдите в Codex: codex login");
        assert!(said("missing", Some("codex")).starts_with("Codex"));
        assert_eq!(
            said("crashed", None),
            "QtArchitect завершился, не дав ответа."
        );
        assert_eq!(said("new-kind", None), "QtArchitect не составил записку.");
    }
}
