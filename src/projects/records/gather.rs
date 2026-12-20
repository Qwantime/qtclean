//! What a record is given beside the survey: the folder it goes to, the session logs the
//! inventory links to the project, the archive's snapshots of it, and a private place for the
//! context file.

use super::settings::Settings;
use crate::projects::{
    scope::{Project, Snapshot},
    sessions, vault,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The records folder, made if needed. It must lie outside the project: one that would lie
/// inside it is not made, and one that turns out to lie inside it once made is refused.
pub(super) fn folder(settings: &Settings, home: &Path, root: &Path) -> io::Result<PathBuf> {
    let folder = settings.records(home);
    let inside = || {
        io::Error::other(format!(
            "Папка записок {} лежит внутри проекта. Выберите в настройках папку вне его.",
            folder.display()
        ))
    };
    // Where the folder will be once made, its existing part read through links.
    let above = folder
        .ancestors()
        .find_map(|above| Some((above, above.canonicalize().ok()?)));
    let resolved = above.map_or(folder.clone(), |(above, real)| {
        real.join(folder.strip_prefix(above).unwrap_or(Path::new("")))
    });
    if resolved.starts_with(root) {
        return Err(inside());
    }
    let made = fs::create_dir_all(&folder).and_then(|()| folder.canonicalize());
    let real = made.map_err(|e| {
        io::Error::other(format!(
            "Папка записок {} не создаётся: {e}",
            folder.display()
        ))
    })?;
    if real.starts_with(root) {
        let _ = fs::remove_dir(&real);
        return Err(inside());
    }
    Ok(real)
}

/// The session logs a record is given: the project's own, as the survey counts them.
pub(super) fn logs(snapshot: &Snapshot, project: &Project) -> Vec<PathBuf> {
    let logs = sessions::of(snapshot, project).own;
    logs.into_iter().map(|(log, _)| log).collect()
}

/// The Docker volumes the survey lists for the project, by name.
pub(super) fn volumes(survey: &Value) -> Vec<String> {
    let groups = survey["groups"].as_array().into_iter().flatten();
    let docker = groups.filter(|group| group["id"] == "docker");
    let rows = docker.flat_map(|group| group["rows"].as_array().into_iter().flatten());
    let volumes = rows.filter(|row| row["kind"] == "docker-volume");
    volumes
        .filter_map(|row| row["title"].as_str().map(str::to_owned))
        .collect()
}

/// The archive's snapshots of the project, newest first, and a fact when the archive did not
/// answer. An archive that is not set up has none, and nothing is started to learn that.
pub(super) fn archives(
    config: &Path,
    root: &Path,
    volumes: &[String],
) -> (Vec<Value>, Vec<String>) {
    if !vault::glance(config).configured {
        return (vec![], vec![]);
    }
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let Ok(listed) = vault::snapshots(config, Some(&name)) else {
        return (
            vec![],
            vec!["Снимки архива не прочитаны: архив не ответил.".into()],
        );
    };
    let listed = listed
        .iter()
        .filter_map(|row| serde_json::to_value(row).ok());
    (ours(listed.collect(), root, volumes), vec![])
}
/// Of the snapshots tagged with the project's name, which are the project's: another project
/// of the same name is tagged alike. A folder's snapshot is the project's by the folder it was
/// taken of, a volume's by its volume being one the survey lists for the project.
fn ours(listed: Vec<Value>, root: &Path, volumes: &[String]) -> Vec<Value> {
    let under = |row: &Value| {
        let paths = row["paths"].as_array().into_iter().flatten();
        paths
            .filter_map(Value::as_str)
            .any(|path| Path::new(path).starts_with(root))
    };
    let used = |row: &Value| {
        row["volume"]
            .as_str()
            .is_some_and(|v| volumes.iter().any(|o| o == v))
    };
    let ours = listed.into_iter().filter(|row| match row["kind"].as_str() {
        Some("volume") => used(row),
        _ => under(row),
    });
    let mut ours: Vec<Value> = ours
        .map(|row| {
            let kind = match row["kind"].as_str() {
                Some("volume") => "том Docker",
                Some("history") => "история Git",
                _ => "папка проекта",
            };
            json!({"id": row["short_id"], "time": row["time"], "kind": kind})
        })
        .collect();
    ours.reverse();
    ours
}

/// A folder of the record's own in the temporary folder, open to the owner alone, for the
/// context file. It goes with what it holds when the record ends, however it ends.
pub(super) struct Scratch(PathBuf);
impl Scratch {
    pub(super) fn new() -> io::Result<Self> {
        let base = std::env::temp_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos();
        for attempt in 0..100 {
            let pid = std::process::id();
            let path = base.join(format!("qtclean-record-{pid}-{stamp}-{attempt}"));
            let mut folder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
            match folder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("Временная папка для записи не создаётся."))
    }
    /// The context file, readable by the owner alone.
    pub(super) fn write(&self, bytes: &[u8]) -> io::Result<PathBuf> {
        let file = self.0.join("context.json");
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&file)?.write_all(bytes)?;
        Ok(file)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of the snapshots tagged `harbor`, those of `~/Work/sea/harbor` and of a volume the
    /// survey does not list for this project are another's.
    #[test]
    fn a_snapshot_is_the_project_s_by_its_folder_or_by_a_volume_it_uses() {
        let survey = json!({"groups": [{"id": "docker", "rows": [
            {"title": "harbor_pgdata", "kind": "docker-volume"},
            {"title": "harbor-web", "kind": "docker-container"}]}]});
        let volumes = volumes(&survey);
        assert_eq!(volumes, ["harbor_pgdata"]);
        let snapshot = |id: &str, kind: &str, paths: &[&str], volume: Option<&str>| {
            json!({"short_id": id, "time": id, "kind": kind, "paths": paths, "volume": volume,
                "project": "harbor"})
        };
        let listed = vec![
            snapshot("a", "project", &["/w/harbor"], None),
            snapshot("b", "project", &["/w/sea/harbor"], None),
            snapshot("c", "history", &["/w/harbor/.git/qtclean-history"], None),
            snapshot(
                "d",
                "volume",
                &["/docker-volumes/harbor_pgdata.tar"],
                Some("harbor_pgdata"),
            ),
            snapshot(
                "e",
                "volume",
                &["/docker-volumes/sea_pgdata.tar"],
                Some("sea_pgdata"),
            ),
            snapshot("f", "volume", &["/docker-volumes/x.tar"], None),
        ];
        let ours = ours(listed, Path::new("/w/harbor"), &volumes);
        let ids: Vec<&str> = ours.iter().map(|row| row["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["d", "c", "a"]);
        assert_eq!(ours[0]["kind"], "том Docker");
    }
}
