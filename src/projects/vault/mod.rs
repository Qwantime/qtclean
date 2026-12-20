//! The built-in archive: snapshots of a project folder and its Docker volumes in a restic
//! repository that is compressed, deduplicated and optionally protected by a password.
//!
//! The vault runs the `restic` program and touches repository files itself only to pack the
//! repository of an export into one file and to unpack it again. It deletes nothing outside
//! the repository except helper containers and work folders it started, and it writes
//! outside the repository only where a restore, an export or an import was told to.

mod backup;
mod fingerprint;
mod keychain;
mod parcel;
/// The Git history steps run Git the way the vault runs restic: with a budget, a stop on
/// request and what the tool said kept.
pub(in crate::projects) mod process;
mod restic;
mod restore;
mod settings;
mod snapshot;
mod terminal;
mod upkeep;
mod volume;

pub use backup::{Backup, Report as BackupReport, backup, keep_history};
pub use fingerprint::Fingerprint;
pub use parcel::{
    Content, Digests, Export, Exported, FORMAT, Import, Imported, Manifest, Part, VolumeTarget,
    export, import, manifest, noted_sha256, read_whole, sha256,
};
pub use restore::{Destination, restore};
pub use settings::{Compression, Password};
pub use snapshot::snapshots;
pub use terminal::typed;
pub use upkeep::{Verified, forget, prove, verify};
pub use volume::fingerprints;

use process::Watch;
use restic::Restic;
use serde::Serialize;
use serde_json::Value;
use settings::Settings;
use snapshot::Snapshot;
use std::{
    fs,
    io::{self, BufRead},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

/// A status request gives up on a question the repository takes longer than this to answer.
const ANSWER: Duration = Duration::from_secs(20);

#[derive(Serialize)]
pub struct Status {
    restic: Program,
    configured: bool,
    repo: Option<String>,
    password: Option<Password>,
    compression: Option<Compression>,
    /// The repository opened and listed its snapshots.
    reachable: bool,
    /// Why the vault cannot be used, or what could not be measured.
    problem: Option<String>,
    snapshots: Option<usize>,
    last_snapshot: Option<String>,
    /// What the stored data takes in the repository after deduplication and compression.
    stored_bytes: Option<u64>,
    /// The same data after deduplication, before compression.
    unique_bytes: Option<u64>,
    /// What all snapshots would take if each were restored on its own.
    logical_bytes: Option<u64>,
}
#[derive(Serialize)]
struct Program {
    found: bool,
    path: Option<PathBuf>,
    version: Option<String>,
}
#[derive(Serialize)]
pub struct Setup {
    repo: String,
    password: Password,
    compression: Compression,
    /// The repository did not exist and was created.
    created: bool,
}

/// Whether the vault can take a snapshot now, for an operation that will rely on one.
#[derive(Clone, Default, Serialize)]
pub struct Readiness {
    pub configured: bool,
    /// The repository opened with the password the vault keeps.
    pub reachable: bool,
    pub repo: Option<String>,
    /// restic's own id of the repository: another one at the same path has another id.
    pub id: Option<String>,
    pub problem: Option<String>,
}
/// Opens the repository and asks nothing more, so the answer comes at once whatever the
/// repository holds. A vault that cannot be used is a state to show, not a failure.
pub fn readiness(config: &Path) -> Readiness {
    let _stop = Watch::start();
    let mut state = Readiness::default();
    let opened = Settings::load(config).and_then(|settings| {
        let Some(settings) = settings else {
            return Ok(None);
        };
        state.configured = true;
        state.repo = Some(settings.repo.clone());
        let restic = Restic::with(settings, None)?;
        let repository: Value = restic.json(&["--no-lock", "cat", "config"], Some(ANSWER))?;
        Ok(repository["id"].as_str().map(str::to_owned))
    });
    match opened {
        Ok(Some(id)) => {
            state.reachable = true;
            state.id = Some(id);
        }
        Ok(None) if state.configured => {
            state.problem = Some("restic не назвал идентификатор хранилища.".into());
        }
        Ok(None) => state.problem = Some("Хранилище архива не настроено.".into()),
        Err(e) => state.problem = Some(e.to_string()),
    }
    state
}

/// What the settings say about the archive, without opening it. No program is started, so a
/// look that runs every time a project is opened can ask: reachable means only that the
/// repository's folder is there.
pub fn glance(config: &Path) -> Readiness {
    let mut state = Readiness::default();
    match Settings::load(config) {
        Ok(Some(settings)) => {
            state.configured = true;
            state.reachable = settings.folder().is_dir();
            state.repo = Some(settings.repo);
        }
        Ok(None) => state.problem = Some("Хранилище архива не настроено.".into()),
        Err(e) => state.problem = Some(e.to_string()),
    }
    state
}

/// What the vault is set up with and what it holds. Answers without a prompt even when restic
/// is missing or the repository is out of reach: those are states to show, not failures.
pub fn status(config: &Path) -> io::Result<Status> {
    let _stop = Watch::start();
    let binary = Restic::binary();
    let settings = Settings::load(config)?;
    let mut status = Status {
        restic: Program {
            found: binary.is_ok(),
            version: binary
                .as_ref()
                .ok()
                .and_then(|path| Restic::version(path).ok()),
            path: binary.as_ref().ok().cloned(),
        },
        configured: settings.is_some(),
        repo: settings.as_ref().map(|settings| settings.repo.clone()),
        password: settings.as_ref().map(|settings| settings.password),
        compression: settings.as_ref().map(|settings| settings.compression),
        reachable: false,
        problem: binary.as_ref().err().map(io::Error::to_string),
        snapshots: None,
        last_snapshot: None,
        stored_bytes: None,
        unique_bytes: None,
        logical_bytes: None,
    };
    let (Ok(_), Some(settings)) = (binary, settings) else {
        return Ok(status);
    };
    let restic = Restic::with(settings, None)?;
    // The list goes first and alone: it tells whether the repository answers at all, and on
    // the first contact it makes restic's cache folder, which two restic processes started at
    // once would race to create.
    let listed = match Snapshot::list(&restic, None, ANSWER) {
        Ok(listed) => listed,
        Err(e) => {
            status.problem = Some(e.to_string());
            return Ok(status);
        }
    };
    status.reachable = true;
    status.snapshots = Some(listed.len());
    status.last_snapshot = listed.last().map(|snapshot| snapshot.time().to_owned());
    // Each question opens the repository anew, so the two sizes are asked at once.
    let size = |mode: &'static str| {
        let restic = &restic;
        move || restic.json::<Value>(&["--no-lock", "stats", "--mode", mode], Some(ANSWER))
    };
    let (stored, logical) = thread::scope(|scope| {
        let stored = scope.spawn(size("raw-data"));
        let logical = scope.spawn(size("restore-size"));
        (stored.join(), logical.join())
    });
    match (stored, logical) {
        (Ok(Ok(stored)), Ok(Ok(logical))) => {
            // restic leaves out a size that is zero.
            let bytes = |answer: &Value, key: &str| Some(answer[key].as_u64().unwrap_or(0));
            status.stored_bytes = bytes(&stored, "total_size");
            status.unique_bytes = bytes(&stored, "total_uncompressed_size");
            status.logical_bytes = bytes(&logical, "total_size");
        }
        (Ok(Err(e)), _) | (_, Ok(Err(e))) => {
            status.problem = Some(format!("Размер хранилища не подсчитан. {e}"));
        }
        _ => status.problem = Some("Размер хранилища не подсчитан.".into()),
    }
    Ok(status)
}

/// Remembers the repository in `vault.json` and creates it if it does not exist yet. With
/// `Password::Keychain` the password is one line of `typed`.
///
/// The keychain learns a password only after that password has opened the repository, so a
/// mistyped one never replaces a working item.
pub fn setup(
    config: &Path,
    repo: &str,
    password: Password,
    compression: Compression,
    typed: &mut dyn BufRead,
) -> io::Result<Setup> {
    let _stop = Watch::start();
    let settings = Settings::new(repo, password, compression)?;
    let typed = match password {
        Password::Keychain if !cfg!(target_os = "macos") => {
            return Err(io::Error::other(
                "Связка ключей есть только в macOS. Выберите хранилище без пароля.",
            ));
        }
        Password::Keychain => Some(keychain::read(typed)?),
        Password::None => None,
    };
    // restic reads a typed password from its input.
    let first = Restic::with(settings.clone(), typed.clone())?;
    let created = !first.exists()?;
    if created {
        let folder = settings.folder();
        if fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some()) {
            return Err(io::Error::other(format!(
                "Папка {} не пуста и не хранилище restic. Выберите новую или пустую папку.",
                folder.display()
            )));
        }
        // A password kept for this path belongs to a repository that is not there now, most
        // likely on a disk that is not connected. A new repository would take its place in
        // the keychain, and that password may exist nowhere else.
        if typed.is_some() && keychain::holds(repo)? {
            return Err(io::Error::other(format!(
                "В связке ключей уже есть пароль хранилища {repo}, а самого хранилища там нет. \
                 Проверьте, подключён ли диск. Если прежнее хранилище удалено навсегда, удалите \
                 его пароль в программе «Связка ключей» и повторите."
            )));
        }
        first.each(&["init"], &mut |_| {}, None)?;
    }
    let remember = || {
        if let Some(typed) = &typed {
            keychain::store(repo, typed)?;
            // The same question again, asked the way every later command will ask it.
            if !Restic::with(settings.clone(), None)?.exists()? {
                return Err(io::Error::other(
                    "Хранилище не открылось паролем из связки ключей.",
                ));
            }
        }
        settings.save(config)
    };
    // The owner must not be left guessing which password the new repository took.
    remember().map_err(|failure| match (created, &typed) {
        (true, Some(_)) => io::Error::other(format!(
            "{failure} Хранилище уже создано с введённым паролем: повторите настройку с ним же."
        )),
        _ => failure,
    })?;
    Ok(Setup {
        repo: settings.repo,
        password,
        compression,
        created,
    })
}
