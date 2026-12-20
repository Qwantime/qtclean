//! Brings an export back. The file is unpacked into a work folder beside the destination and
//! opened with the password the owner types; the project folder is restored there and
//! verified, and takes the destination's place in one step. Then the named volumes are
//! filled the way a restore fills a volume. Whichever way the run ends, the work folder goes.

use super::{
    note::noted_sha256,
    packing::{self, Meter},
    work::{Work, fits, tidy},
};
use crate::projects::vault::{
    parcel,
    process::{Watch, halted},
    restic::Restic,
    restore::{self, holds_data},
    settings::Compression,
    snapshot::{Kind, Snapshot},
    volume::{Engine, named},
};
use serde::Serialize;
use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

const WRONG: &str = "Пароль не подходит к этому файлу выгрузки.";
const DAMAGED: &str =
    "Файл выгрузки повреждён: его SHA-256 не совпадает с записанным в заметке рядом с ним.";
const EITHER: &str = "Пароль не подходит к этому файлу выгрузки, или файл повреждён.";

/// A volume of the export and the Docker volume it is unfolded into, written `name=target`.
#[derive(Clone)]
pub struct VolumeTarget {
    pub volume: String,
    pub target: String,
}
impl FromStr for VolumeTarget {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let Some((volume, target)) = text.split_once('=') else {
            return Err("ожидается том_в_выгрузке=том_Docker".into());
        };
        named(volume)
            .and(named(target))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            volume: volume.into(),
            target: target.into(),
        })
    }
}
/// What to bring back and where to.
pub struct Import<'a> {
    pub file: &'a Path,
    /// A new or empty folder inside an existing one.
    pub to: &'a Path,
    pub volumes: &'a [VolumeTarget],
}
#[derive(Serialize)]
pub struct Imported {
    restored: PathBuf,
    /// Files and folders written.
    files: u64,
    bytes: u64,
    /// The Docker volumes filled.
    volumes: Vec<String>,
    /// Work folders of killed imports removed on the way.
    warnings: Vec<String>,
}

/// The destination as a full path inside a folder that exists, if it is free to write into.
fn destination(to: &Path) -> io::Result<PathBuf> {
    let full = std::path::absolute(to)?;
    let (Some(parent), Some(name)) = (full.parent(), full.file_name()) else {
        return Err(io::Error::other(format!(
            "В {} проект не развернуть: нужна новая папка.",
            to.display()
        )));
    };
    let parent = parent.canonicalize().ok().filter(|parent| parent.is_dir());
    let parent = parent.ok_or_else(|| {
        io::Error::other(format!(
            "Папка {} не найдена: проект разворачивается в папку внутри существующей.",
            full.parent().unwrap_or(&full).display()
        ))
    })?;
    let to = parent.join(name);
    if fs::symlink_metadata(&to).is_ok_and(|seen| seen.file_type().is_symlink()) {
        return Err(io::Error::other(format!(
            "{} — ссылка, а не папка. Укажите саму папку или новую.",
            to.display()
        )));
    }
    if holds_data(&to)? {
        return Err(io::Error::other(format!(
            "Папка {} не пуста. Выгрузка разворачивается только в новую или пустую папку.",
            to.display()
        )));
    }
    Ok(to)
}
/// The snapshot the manifest names, if the repository holds it as that kind.
fn found(restic: &Restic, id: &str, kind: Kind) -> io::Result<Snapshot> {
    let snapshot = Snapshot::find(restic, id)?;
    if snapshot.kind() != kind {
        return Err(io::Error::other(format!(
            "Снимок {} в выгрузке не того рода, что записан в её описании.",
            snapshot.short_id()
        )));
    }
    Ok(snapshot)
}

/// Unfolds the export into `request.to` and the named volumes. The password is the first
/// line of `typed`. Progress goes to `progress` in the stages `unpack`, `restore` and
/// `volume`.
pub fn import(
    request: &Import,
    typed: &mut dyn BufRead,
    progress: &mut (dyn Write + Send),
) -> io::Result<Imported> {
    // Read before a stop is watched for: a Ctrl-C while the password is awaited ends the
    // program.
    let mut line = String::new();
    typed.read_line(&mut line)?;
    let password = line.trim_end_matches(['\n', '\r']).to_owned();
    if password.is_empty() {
        return Err(io::Error::other(
            "Не введён пароль выгрузки: он ждётся первой строкой на входе.",
        ));
    }
    let _stop = Watch::start();
    // Everything that can be refused is refused before anything is written.
    let listed = parcel::manifest(request.file)?;
    for wanted in request.volumes {
        if listed.volume(&wanted.volume).is_none() {
            return Err(io::Error::other(format!(
                "В выгрузке нет тома {}.",
                wanted.volume
            )));
        }
    }
    let to = destination(request.to)?;
    if !request.volumes.is_empty() {
        free_volumes(request.volumes)?;
    }
    let beside = to.parent().unwrap_or(&to).to_owned();
    let warnings = tidy(&beside, "import", progress);
    // The unpacked repository and the restored project each take about as much as the file.
    fits(&beside, 2 * fs::metadata(request.file)?.len(), &[])?;
    let work = Work::create(&beside, "import")?;
    let repo = work.path().join("repo");
    fs::create_dir(&repo)?;
    let restic = Restic::apart(&repo, Compression::default(), password)?;
    let mut opened = |progress: &mut (dyn Write + Send)| {
        if !repo.join("config").is_file() {
            return Err(io::Error::other("В файле выгрузки нет хранилища restic."));
        }
        match restic.opens() {
            Ok(true) => Ok(()),
            Ok(false) => Err(io::Error::other(refused(request.file, progress))),
            // restic may find a damaged key before it tries the password.
            Err(failure) => match refused(request.file, progress) {
                DAMAGED => Err(io::Error::other(DAMAGED)),
                _ => Err(failure),
            },
        }
    };
    let manifest = packing::unpack(request.file, &repo, &mut opened, progress)?;
    let folder = manifest.folder();
    let folder = folder.ok_or_else(|| io::Error::other("В выгрузке нет папки проекта."))?;
    let snapshot = found(&restic, &folder.id, Kind::Project)?;
    let staged = work.path().join("restored");
    // What a failed restore wrote is in the work folder, which goes with the run.
    let done = restore::into_folder(&restic, &snapshot, &staged, progress).map_err(|failure| {
        let failure = failure.to_string();
        io::Error::other(format!(
            "{} Ничего не развёрнуто: папка {} не тронута.",
            failure.trim_end(),
            to.display()
        ))
    })?;
    halted()?;
    // Within one folder a rename is one step: the destination holds either nothing or the
    // whole project.
    fs::rename(&staged, &to)
        .map_err(|e| io::Error::other(format!("Проект не встал на место {}: {e}", to.display())))?;
    let mut volumes = Vec::new();
    for wanted in request.volumes {
        let mut filled = || {
            let part = manifest.volume(&wanted.volume);
            let part = part.ok_or_else(|| io::Error::other("Описание выгрузки изменилось."))?;
            let snapshot = found(&restic, &part.id, Kind::Volume)?;
            Meter::start(progress, ("volume", &wanted.target), (None, None));
            let mut report = restore::Report::of(&snapshot);
            restore::into_volume(&restic, &snapshot, (&wanted.target, false), &mut report)
        };
        if let Err(failure) = filled() {
            return Err(unfilled(&to, &volumes, &wanted.target, &failure));
        }
        volumes.push(wanted.target.clone());
    }
    Ok(Imported {
        restored: to,
        files: done.files_restored,
        bytes: done.bytes_restored,
        volumes,
        warnings,
    })
}

/// Why no key opened the repository. With the note beside the file, a file that differs from
/// it is told as damaged; without one, either may be the cause.
fn refused(file: &Path, progress: &mut (dyn Write + Send)) -> &'static str {
    let Ok(noted) = noted_sha256(file) else {
        return EITHER;
    };
    // The whole file is read: for a large one that takes a while, so it is said first.
    let size = fs::metadata(file).map(|seen| seen.len()).ok();
    let checking = ("verify", "Пароль не подошёл: проверяем, цел ли файл…");
    Meter::start(progress, checking, (size, None));
    let stop = || halted().is_err();
    match parcel::read_whole(file, &stop) {
        Ok((_, read)) if read == noted => WRONG,
        Ok(_) => DAMAGED,
        Err(_) => EITHER,
    }
}
/// Every target volume is new or empty and free, before anything is unpacked.
fn free_volumes(volumes: &[VolumeTarget]) -> io::Result<()> {
    let docker = Engine::connect()?;
    for wanted in volumes {
        let target = &wanted.target;
        if !docker.exists(target)? {
            continue;
        }
        let users = docker.users(target);
        if !users.is_empty() {
            return Err(io::Error::other(format!(
                "Том Docker {target} подключён к работающему контейнеру {}. Остановите его или \
                 выберите для тома из выгрузки другое имя.",
                users.join(", ")
            )));
        }
        if !docker.is_empty(target)? {
            return Err(io::Error::other(format!(
                "Том Docker {target} уже есть и не пуст. Выберите для тома из выгрузки другое \
                 имя."
            )));
        }
    }
    Ok(())
}
/// A volume that could not be filled after the project took its place: what is done, what
/// is not, and how to go on.
fn unfilled(to: &Path, filled: &[String], target: &str, failure: &io::Error) -> io::Error {
    let mut said = format!("Проект развёрнут в {}.", to.display());
    if !filled.is_empty() {
        said += &format!(" Тома заполнены: {}.", filled.join(", "));
    }
    said += &format!(
        " Том {target} не заполнен: {} Чтобы развернуть его, разверните этот файл ещё раз в \
         новую папку с этим томом под новым именем, а лишнюю папку удалите.",
        failure.to_string().trim_end()
    );
    io::Error::other(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_goes_to_a_target_named_plainly() {
        let pair: VolumeTarget = "atlas_pg=atlas_pg-copy".parse().unwrap();
        assert_eq!(
            (pair.volume.as_str(), pair.target.as_str()),
            ("atlas_pg", "atlas_pg-copy")
        );
        for wrong in ["atlas_pg", "=x", "x=", "x=../etc", "x=a=b"] {
            assert!(wrong.parse::<VolumeTarget>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_destination_is_new_or_empty_inside_an_existing_folder() {
        let base = tempfile::tempdir().unwrap();
        let base = base.path().canonicalize().unwrap();
        assert_eq!(destination(&base.join("new")).unwrap(), base.join("new"));
        let missing = destination(&base.join("absent/new"))
            .unwrap_err()
            .to_string();
        assert!(missing.contains("не найдена"), "{missing}");
        fs::create_dir(base.join("empty")).unwrap();
        assert!(destination(&base.join("empty")).is_ok());
        fs::write(base.join("empty/.DS_Store"), "").unwrap();
        assert!(destination(&base.join("empty")).is_err());
    }
}
