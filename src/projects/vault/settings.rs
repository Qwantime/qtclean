//! `vault.json` in the app's folder: where the archive lives and how it is opened.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

/// The keychain tool reads its command from one line of limited length.
const LONGEST: usize = 1024;

/// How the repository password is kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Password {
    /// In the macOS login keychain.
    Keychain,
    /// The repository has an empty password.
    None,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compression {
    #[default]
    Auto,
    Max,
    Off,
}
impl Compression {
    /// The value of restic's `--compression`.
    pub(super) fn flag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Max => "max",
            Self::Off => "off",
        }
    }
}
/// The command line and the settings file spell a choice the same way.
fn choice<T: DeserializeOwned>(text: &str, expected: &str) -> Result<T, String> {
    serde_json::from_value(text.into()).map_err(|_| format!("ожидается {expected}"))
}
impl FromStr for Password {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        choice(text, "keychain или none")
    }
}
impl FromStr for Compression {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        choice(text, "auto, max или off")
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Settings {
    pub repo: String,
    pub password: Password,
    #[serde(default)]
    pub compression: Compression,
}
impl Settings {
    /// The repository is a folder, named by its full path. A network address is refused: the
    /// tools run without the environment that holds cloud keys and the ssh agent, an ssh
    /// prompt would hang a status request, and an address may carry a password of its own.
    /// Also refused is a path that restic or the keychain tool would read differently from
    /// how it is written.
    pub(super) fn new(
        repo: &str,
        password: Password,
        compression: Compression,
    ) -> io::Result<Self> {
        let unsafe_letter = |c: char| c.is_control() || c == '"' || c == '\\';
        if repo != repo.trim() || repo.len() > LONGEST || !Path::new(repo).is_absolute() {
            return Err(io::Error::other(format!(
                "Хранилище — это папка на этом компьютере или подключённом диске. Укажите \
                 полный путь к ней, а не «{repo}»."
            )));
        }
        if repo.chars().any(unsafe_letter) {
            return Err(io::Error::other(
                "Путь к хранилищу не должен содержать кавычек \", обратной косой черты и \
                 управляющих символов.",
            ));
        }
        Ok(Self {
            repo: repo.into(),
            password,
            compression,
        })
    }
    fn file(config: &Path) -> PathBuf {
        config.join("vault.json")
    }
    pub(super) fn load(config: &Path) -> io::Result<Option<Self>> {
        let raw = match fs::read(Self::file(config)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let saved: Self = serde_json::from_slice(&raw)
            .map_err(|e| io::Error::other(format!("Файл vault.json повреждён: {e}")))?;
        Self::new(&saved.repo, saved.password, saved.compression).map(Some)
    }
    /// Replaces the file in one step, so a reader never sees half of it.
    pub(super) fn save(&self, config: &Path) -> io::Result<()> {
        fs::create_dir_all(config)?;
        let draft = config.join(format!("vault.json.{}", std::process::id()));
        fs::write(&draft, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&draft, Self::file(config)).inspect_err(|_| {
            let _ = fs::remove_file(&draft);
        })
    }
    pub(super) fn folder(&self) -> &Path {
        Path::new(&self.repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(repo: &str) -> io::Result<Settings> {
        Settings::new(repo, Password::None, Compression::Auto)
    }

    #[test]
    fn a_repository_is_a_folder_named_by_its_full_path() {
        let folder = "/Volumes/Backup disk/мой архив";
        assert_eq!(new(folder).unwrap().folder(), Path::new(folder));
        for elsewhere in [
            "",
            "~/Backups/x",
            "Backups/x",
            " /b",
            "sftp:host:/srv/restic",
            "rest:https://user:secret@host/",
            "s3:s3.amazonaws.com/bucket",
            "local:/b",
        ] {
            let reason = new(elsewhere).err().unwrap().to_string();
            assert!(reason.contains("Укажите полный путь"), "{elsewhere:?}");
        }
        for misread in ["/a\"b", "/a\\b", "/a\nb"] {
            let reason = new(misread).err().unwrap().to_string();
            assert!(reason.contains("не должен содержать"), "{misread:?}");
        }
        assert!(new(&format!("/{}", "a".repeat(LONGEST))).is_err());
    }

    #[test]
    fn settings_survive_a_round_trip_and_reject_unknown_choices() {
        let config = tempfile::tempdir().unwrap();
        assert!(Settings::load(config.path()).unwrap().is_none());
        let app = config.path().join("QtClean");
        Settings::new("/b", Password::Keychain, Compression::Max)
            .unwrap()
            .save(&app)
            .unwrap();
        let text = fs::read_to_string(app.join("vault.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"repo": "/b", "password": "keychain", "compression": "max"})
        );
        let loaded = Settings::load(&app).unwrap().unwrap();
        assert_eq!(loaded.password, Password::Keychain);
        assert_eq!(loaded.compression, Compression::Max);
        assert_eq!(fs::read_dir(&app).unwrap().count(), 1);
        assert_eq!("off".parse(), Ok(Compression::Off));
        assert!("fastest".parse::<Compression>().is_err());
        assert!("prompt".parse::<Password>().is_err());
        fs::write(app.join("vault.json"), r#"{"repo":"x","password":"none"}"#).unwrap();
        assert!(Settings::load(&app).is_err());
    }
}
