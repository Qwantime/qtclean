//! `records-settings.json` in the app's folder, beside the archive's `vault.json`: QtClean's own
//! folder for records and exports, and the program the owner chose as QtArchitect.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

/// QtClean's own folder in the home folder, unless the settings name another.
const DEFAULT: &str = "Documents/QtClean";
/// The records lie in this folder of it.
const RECORDS: &str = "Записки";
/// The file name of QtArchitect.
pub(super) const NAME: &str = "qt-architect";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Settings {
    /// QtClean's folder for records and exports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// The path of `qt-architect`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
}
impl Settings {
    fn file(config: &Path) -> PathBuf {
        config.join("records-settings.json")
    }
    /// The settings as far as they can be taken, and what was wrong with what was left out.
    /// A file that cannot be read, a folder that is not a full path without `..` and a program
    /// not named by a full path leave the default in their place, so a choice saved by an
    /// older build never stands in the way of choosing again.
    pub(super) fn load(config: &Path) -> (Self, Wrong) {
        let mut wrong = Wrong::default();
        let parsed = match fs::read(Self::file(config)) {
            Ok(raw) => serde_json::from_slice::<Self>(&raw).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), wrong),
            Err(e) => Err(e.to_string()),
        };
        let mut settings = match parsed {
            Ok(settings) => settings,
            Err(e) => {
                wrong.file = Some(e);
                return (Self::default(), wrong);
            }
        };
        wrong.folder = settings.folder.take_if(|folder| plain(folder).is_err());
        wrong.program = settings
            .program
            .take_if(|program| !program.is_absolute() || !named(program));
        (settings, wrong)
    }
    /// Takes the folder and the program the owner chose. An empty path brings back the
    /// default; anything else is a full path, without `..` in the folder's, and the program a
    /// file that runs.
    pub(super) fn choose(
        &mut self,
        folder: Option<&Path>,
        program: Option<&Path>,
    ) -> io::Result<()> {
        let chosen = |path: &Path| (!path.as_os_str().is_empty()).then(|| path.to_path_buf());
        if let Some(folder) = folder.map(chosen) {
            folder.as_deref().map(plain).transpose()?;
            self.folder = folder;
        }
        if let Some(program) = program.map(chosen) {
            let wrong = |path: &&Path| !path.is_absolute() || !runs(path);
            if let Some(path) = program.as_deref().filter(wrong) {
                return Err(io::Error::other(format!(
                    "{} — не программа. Выберите файл qt-architect, например в ~/.cargo/bin.",
                    path.display()
                )));
            }
            // A file of another name is refused before anything runs it.
            if program.as_deref().is_some_and(|path| !named(path)) {
                return Err(io::Error::other(
                    "Это не QtArchitect: программа должна называться qt-architect.",
                ));
            }
            self.program = program;
        }
        Ok(())
    }
    /// Replaces the file in one step, so a reader never sees half of it.
    pub(super) fn save(&self, config: &Path) -> io::Result<()> {
        save(
            config,
            "records-settings.json",
            &serde_json::to_vec_pretty(self)?,
        )
    }
    /// QtClean's folder for records and exports.
    pub(super) fn folder(&self, home: &Path) -> PathBuf {
        self.folder.clone().unwrap_or_else(|| home.join(DEFAULT))
    }
    /// The folder the records lie in.
    pub(super) fn records(&self, home: &Path) -> PathBuf {
        self.folder(home).join(RECORDS)
    }
}

/// What the settings file held that could not be taken.
#[derive(Debug, Default)]
pub(super) struct Wrong {
    /// Why the file could not be read at all.
    pub file: Option<String>,
    pub folder: Option<PathBuf>,
    pub program: Option<PathBuf>,
}
impl Wrong {
    /// What the owner is told of it, in one sentence, if anything was wrong.
    pub(super) fn said(&self) -> Option<String> {
        if let Some(e) = &self.file {
            return Some(format!(
                "Файл records-settings.json не читается ({e}); взяты настройки по умолчанию."
            ));
        }
        let folder = self
            .folder
            .iter()
            .map(|f| format!("папка записок {}", f.display()));
        let program = self
            .program
            .iter()
            .map(|p| format!("программа {}", p.display()));
        let wrong: Vec<String> = folder.chain(program).collect();
        (!wrong.is_empty()).then(|| {
            format!(
                "В настройках записок указано то, что QtClean не берёт (не полный путь, «..» \
                 или программа не qt-architect): {}. Взято значение по умолчанию; выберите \
                 заново.",
                wrong.join(", ")
            )
        })
    }
}

/// A folder named by its full path, that reads the same however links lie: no `..` in it.
fn plain(folder: &Path) -> io::Result<()> {
    let back = folder.components().any(|part| part == Component::ParentDir);
    if !folder.is_absolute() || back {
        return Err(io::Error::other(
            "Папку записок укажите полным путём от корня диска, без «..».",
        ));
    }
    Ok(())
}

/// A file named as QtArchitect is: nothing else is ever run as it.
pub(super) fn named(path: &Path) -> bool {
    path.file_name() == Some(NAME.as_ref())
}
/// A file that runs: on unix one with an execute bit.
pub(super) fn runs(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}

/// Writes `name` in the app's folder in one step, so a reader never sees half of it. The draft
/// reaches the disk before it takes the name, so a crash leaves the old file or the new one,
/// never an empty one, and a draft that failed is removed.
pub(super) fn save(config: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(config)?;
    let draft = config.join(format!("{name}.{}", std::process::id()));
    let written = fs::File::create(&draft).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    written
        .and_then(|()| fs::rename(&draft, config.join(name)))
        .inspect_err(|_| {
            let _ = fs::remove_file(&draft);
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_folder_and_the_program_are_kept_and_an_empty_path_brings_back_the_default() {
        let temp = tempfile::tempdir().unwrap();
        let (config, home) = (temp.path().join("app"), temp.path().join("home"));
        let program = temp.path().join("qt-architect");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let (mut settings, wrong) = Settings::load(&config);
        assert_eq!(wrong.said(), None);
        assert_eq!(
            settings.records(&home),
            home.join("Documents/QtClean/Записки")
        );
        let elsewhere = temp.path().join("Records");
        settings.choose(Some(&elsewhere), Some(&program)).unwrap();
        settings.save(&config).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(config.join("records-settings.json")).unwrap())
                .unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"folder": elsewhere, "program": program})
        );
        let mut loaded = Settings::load(&config).0;
        assert_eq!(loaded.records(&home), elsewhere.join("Записки"));
        loaded.choose(Some(Path::new("")), None).unwrap();
        assert_eq!(loaded.folder(&home), home.join("Documents/QtClean"));
        assert_eq!(loaded.program.as_deref(), Some(program.as_path()));
        assert_eq!(fs::read_dir(&config).unwrap().count(), 1);
    }

    #[test]
    fn a_relative_folder_and_a_file_that_does_not_run_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        for folder in ["Records", "/Users/someone/Work/harbor/../Records"] {
            let refused = settings.choose(Some(Path::new(folder)), None).unwrap_err();
            assert!(
                refused.to_string().contains("без «..»"),
                "{folder}: {refused}"
            );
        }
        let text = temp.path().join("notes.txt");
        fs::write(&text, "x").unwrap();
        let program = temp.path().join("qt-architect");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        // A script of another name is refused before anything runs it.
        let deploy = temp.path().join("deploy.sh");
        fs::write(
            &deploy,
            format!("#!/bin/sh\ntouch {}/ran\n", temp.path().display()),
        )
        .unwrap();
        fs::set_permissions(&deploy, fs::Permissions::from_mode(0o755)).unwrap();
        let refused = settings
            .choose(None, Some(&deploy))
            .unwrap_err()
            .to_string();
        assert_eq!(
            refused,
            "Это не QtArchitect: программа должна называться qt-architect."
        );
        assert!(!temp.path().join("ran").exists());
        let relative = program.strip_prefix("/").unwrap().to_path_buf();
        for wrong in [
            text,
            temp.path().to_path_buf(),
            temp.path().join("gone"),
            relative,
        ] {
            let refused = settings.choose(None, Some(&wrong)).unwrap_err();
            assert!(refused.to_string().contains("не программа"), "{refused}");
        }
        assert_eq!(settings, Settings::default());
    }

    /// A value an older build saved that this one does not take is left out and said, and a
    /// file that cannot be read gives the defaults: neither stands in the way of a new choice.
    #[test]
    fn what_cannot_be_taken_from_saved_settings_is_said_and_does_not_block_a_new_choice() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("records-settings.json");
        fs::write(&file, r#"{"folder": 1}"#).unwrap();
        let (settings, wrong) = Settings::load(temp.path());
        assert_eq!(settings, Settings::default());
        assert!(wrong.said().unwrap().contains("не читается"), "{wrong:?}");
        fs::write(
            &file,
            r#"{"folder": "/a/../b", "program": "bin/qt-architect"}"#,
        )
        .unwrap();
        let (mut settings, wrong) = Settings::load(temp.path());
        assert_eq!(settings, Settings::default());
        let said = wrong.said().unwrap();
        assert!(
            said.contains("папка записок /a/../b, программа bin/qt-architect"),
            "{said}"
        );
        settings
            .choose(Some(Path::new("")), Some(Path::new("")))
            .unwrap();
        settings.save(temp.path()).unwrap();
        assert_eq!(Settings::load(temp.path()).1.said(), None);
    }

    #[test]
    fn a_write_that_fails_leaves_no_draft_and_the_old_file_stays() {
        let temp = tempfile::tempdir().unwrap();
        save(temp.path(), "records.json", b"old").unwrap();
        // The name is taken by a folder: the rename fails.
        fs::create_dir_all(temp.path().join("taken.json/inside")).unwrap();
        assert!(save(temp.path(), "taken.json", b"new").is_err());
        let names: Vec<String> = fs::read_dir(temp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(fs::read(temp.path().join("records.json")).unwrap(), b"old");
    }
}
