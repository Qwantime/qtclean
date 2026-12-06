//! One backup: a snapshot of the project folder and one snapshot per Docker volume, each a
//! tar stream that restic reads straight from a helper container.

use super::{
    process::Watch,
    restic::Restic,
    snapshot::{Kind, Summary, tag},
    volume::{Engine, HelperImage, named},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::Instant,
};

/// What to put into the archive.
pub struct Backup<'a> {
    /// The project folder.
    pub project: &'a Path,
    /// Paths inside the project to leave out: full, or relative to the project folder.
    pub excludes: &'a [PathBuf],
    /// Docker volumes to save beside the folder.
    pub volumes: &'a [String],
    /// The owner's note shown in the list of snapshots.
    pub label: Option<&'a str>,
}
#[derive(Serialize)]
pub struct Report {
    project: String,
    root: PathBuf,
    snapshots: Vec<Saved>,
    files: u64,
    bytes: u64,
    /// New data after deduplication, before compression.
    added_bytes: u64,
    /// What the repository grew by.
    stored_bytes: u64,
    helper_image: Option<HelperImage>,
    warnings: Vec<String>,
    duration_seconds: f64,
}
impl Report {
    /// Full ids of the snapshots taken: the project folder first, then one per volume.
    pub fn ids(&self) -> Vec<&str> {
        let ids = self.snapshots.iter().map(|saved| saved.id.as_str());
        ids.collect()
    }
}
#[derive(Serialize)]
struct Saved {
    kind: Kind,
    volume: Option<String>,
    id: String,
    short_id: String,
    files: u64,
    bytes: u64,
    added_bytes: u64,
    stored_bytes: u64,
    duration_seconds: f64,
}
/// The last line restic prints for a backup.
#[derive(Deserialize)]
struct Done {
    snapshot_id: String,
    total_duration: f64,
    #[serde(flatten)]
    summary: Summary,
}

fn text(path: &Path) -> io::Result<&str> {
    path.to_str().ok_or_else(|| {
        io::Error::other(format!(
            "Путь {} записан не в UTF-8, restic его не примет.",
            path.display()
        ))
    })
}
/// A restic exclude pattern that matches exactly this path and nothing else: restic reads
/// `*`, `?` and `[` as wildcards, and `app/[slug]` is an ordinary folder name.
fn pattern(root: &Path, exclude: &Path) -> io::Result<String> {
    let full = if exclude.is_absolute() {
        exclude.canonicalize().unwrap_or_else(|_| exclude.into())
    } else {
        root.join(exclude)
    };
    let climbs = full.components().any(|part| part == Component::ParentDir);
    if climbs || full == root || !full.starts_with(root) {
        return Err(io::Error::other(format!(
            "Исключение {} лежит вне папки проекта.",
            exclude.display()
        )));
    }
    let mut pattern = String::new();
    for letter in text(&full)?.chars() {
        if matches!(letter, '\\' | '*' | '?' | '[') {
            pattern.push('\\');
        }
        pattern.push(letter);
    }
    Ok(pattern)
}
fn label_tag(label: &str) -> io::Result<String> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 200 || label.chars().any(char::is_control) {
        return Err(io::Error::other(
            "Подпись снимка: от 1 до 200 символов в одну строку.",
        ));
    }
    Ok(tag("label", label))
}

struct Run<'a> {
    restic: &'a Restic,
    progress: &'a mut (dyn Write + Send),
    saved: Vec<Saved>,
}
impl Run<'_> {
    /// Takes one snapshot. A snapshot that restic saved without some of the files is a
    /// failure: an archive must not look whole when it is not.
    fn snapshot(&mut self, args: &[&str], kind: Kind, volume: Option<&str>) -> io::Result<()> {
        let item = volume.map_or("project".into(), |name| format!("volume:{name}"));
        let followed = self
            .restic
            .follow::<Done>(args, ("backup", &item), self.progress);
        let (ended, done) = followed.map_err(|stopped| self.kept(stopped))?;
        let Some(done) = done.filter(|_| matches!(ended.code, Some(0 | 3))) else {
            return Err(self.kept(self.restic.fail(&ended)));
        };
        self.saved.push(Saved {
            kind,
            volume: volume.map(str::to_owned),
            short_id: done.snapshot_id.chars().take(8).collect(),
            id: done.snapshot_id,
            files: done.summary.files,
            bytes: done.summary.bytes,
            added_bytes: done.summary.added,
            stored_bytes: done.summary.stored,
            duration_seconds: done.total_duration,
        });
        if ended.code == Some(0) {
            return Ok(());
        }
        Err(self.kept(io::Error::other(format!(
            "Последний снимок неполон: restic не прочитал часть файлов. Ответ restic: {}",
            Restic::said(&ended)
        ))))
    }
    /// A failure does not undo the snapshots already taken, so the message names them.
    fn kept(&self, failure: io::Error) -> io::Error {
        if self.saved.is_empty() {
            return failure;
        }
        let ids: Vec<&str> = self.saved.iter().map(|s| s.short_id.as_str()).collect();
        io::Error::other(format!(
            "{}. Снимки этого запуска остались в хранилище: {}.",
            failure.to_string().trim_end_matches('.'),
            ids.join(", ")
        ))
    }
}

/// Saves the project folder and the named volumes. Progress goes to `progress` as it arrives,
/// one JSON object per line.
pub fn backup(
    config: &Path,
    request: &Backup,
    progress: &mut (dyn Write + Send),
) -> io::Result<Report> {
    let started = Instant::now();
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    let root = request.project.canonicalize().map_err(|e| {
        io::Error::other(format!(
            "Папка проекта {} недоступна: {e}",
            request.project.display()
        ))
    })?;
    let name = root.file_name().map(Path::new).map(text).transpose()?;
    let Some(name) = name.filter(|_| root.is_dir()) else {
        return Err(io::Error::other(format!(
            "{} не папка проекта.",
            root.display()
        )));
    };
    let mut tags = vec!["qtclean".to_owned(), tag("project", name)];
    if let Some(label) = request.label {
        tags.push(label_tag(label)?);
    }
    let mut excludes = Vec::new();
    for exclude in request.excludes {
        excludes.push(pattern(&root, exclude)?);
    }
    // A repository inside the project would otherwise be saved into itself.
    let own = restic.folder().canonicalize().ok();
    if let Some(own) = own.filter(|own| own.starts_with(&root)) {
        excludes.push(pattern(&root, &own)?);
    }
    let mut volumes: Vec<&str> = request.volumes.iter().map(String::as_str).collect();
    volumes.sort_unstable();
    volumes.dedup();
    volumes.iter().try_for_each(|volume| named(volume))?;
    // Everything that can be refused is refused before the first snapshot is taken.
    let (mut engine, mut warnings) = (None, Vec::new());
    if !volumes.is_empty() {
        let docker = Engine::connect()?;
        for volume in &volumes {
            if !docker.exists(volume)? {
                return Err(io::Error::other(format!("Том Docker {volume} не найден.")));
            }
            let users = docker.users(volume);
            if !users.is_empty() {
                warnings.push(format!(
                    "Том {volume} подключён к работающему контейнеру {}: копия может застать \
                     данные на середине записи.",
                    users.join(", ")
                ));
            }
        }
        engine = Some(docker);
    }

    let mut run = Run {
        restic: &restic,
        progress,
        saved: Vec::new(),
    };
    let joined = tags.join(",");
    let mut args = vec!["backup", text(&root)?, "--tag", &joined];
    for exclude in &excludes {
        args.extend(["--exclude", exclude]);
    }
    run.snapshot(&args, Kind::Project, None)?;
    for volume in &volumes {
        let Some(docker) = &engine else { break };
        let helper = docker.pack(volume).map_err(|e| run.kept(e))?;
        let file = format!("/docker-volumes/{volume}.tar");
        let mut tags = tags.clone();
        tags.splice(1..1, ["docker-volume".to_owned(), tag("volume", volume)]);
        let joined = tags.join(",");
        // restic starts the helper itself and saves nothing if the helper fails, so a
        // stream cut short never becomes a snapshot.
        let mut args = vec!["backup", "--stdin-from-command", "--stdin-filename", &file];
        args.extend(["--tag", &joined, "--", "docker"]);
        args.extend(helper.args());
        run.snapshot(&args, Kind::Volume, Some(volume))?;
    }
    let saved = run.saved;
    let sum = |field: fn(&Saved) -> u64| saved.iter().map(field).sum();
    Ok(Report {
        project: name.into(),
        files: sum(|s| s.files),
        bytes: sum(|s| s.bytes),
        added_bytes: sum(|s| s.added_bytes),
        stored_bytes: sum(|s| s.stored_bytes),
        snapshots: saved,
        helper_image: engine.map(|docker| docker.image()),
        warnings,
        duration_seconds: started.elapsed().as_secs_f64(),
        root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exclude_is_one_literal_path_inside_the_project() {
        let root = Path::new("/Work/shop");
        let matched = |exclude: &str| pattern(root, Path::new(exclude)).unwrap();
        assert_eq!(matched("node_modules"), "/Work/shop/node_modules");
        assert_eq!(matched("/Work/shop/target"), "/Work/shop/target");
        assert_eq!(
            matched("app/[slug]/*.log?"),
            "/Work/shop/app/\\[slug]/\\*.log\\?"
        );
        for outside in [
            "../other",
            "/Work/shop",
            "/Work/shop-2/x",
            "/etc",
            "a/../../b",
            "",
        ] {
            let reason = pattern(root, Path::new(outside)).unwrap_err().to_string();
            assert!(reason.contains("вне папки проекта"), "{outside}: {reason}");
        }
    }

    #[test]
    fn a_label_is_one_short_line() {
        assert_eq!(
            label_tag("  перед чисткой, v2 ").unwrap(),
            "label:перед чисткой%2C v2"
        );
        for refused in ["", "   ", "two\nlines", &"д".repeat(201)] {
            assert!(label_tag(refused).is_err(), "{refused:?}");
        }
    }
}
