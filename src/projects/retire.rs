//! Whole-project retirement is an explicit Finder move for an idle primary checkout.
use crate::{
    cleanup::{self, Outcome},
    disk,
    host::{Activity, git},
    model::digest,
    projects::libraries,
    scope::{Project, Snapshot},
};
use serde::Serialize;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Preview {
    bytes: Option<u64>,
    token: Option<String>,
    reason: String,
}
fn check_git(root: &Path) -> io::Result<Vec<u8>> {
    let output = |args: &[&str]| git(root, args)?.output();
    let admin = root.join(".git");
    if !disk::physical(&admin)
        || !admin.is_dir()
        || root.join(".gitmodules").exists()
        || [
            "index.lock",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-apply",
            "rebase-merge",
            "sequencer",
            "BISECT_START",
            "objects/info/alternates",
        ]
        .iter()
        .any(|s| admin.join(s).exists())
    {
        return Err(io::Error::other(
            "Нужна самостоятельная основная копия Git без подмодулей и незавершённых операций.",
        ));
    }
    let list = output(&["worktree", "list", "--porcelain", "-z"])?;
    let paths: Vec<_> = list
        .split(|&b| b == 0)
        .filter_map(|s| s.strip_prefix(b"worktree "))
        .collect();
    if paths != [root.as_os_str().as_encoded_bytes()] {
        return Err(io::Error::other("У репозитория есть другие рабочие копии."));
    }
    if !output(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--ignored=matching",
        "--untracked-files=normal",
        "--ignore-submodules=none",
    ])?
    .is_empty()
        || output(&["ls-files", "-v", "-z"])?
            .split(|&b| b == 0)
            .any(|s| {
                s.first()
                    .is_some_and(|b| b.is_ascii_lowercase() || *b == b'S')
            })
    {
        return Err(io::Error::other(
            "В проекте есть локальные изменения, игнорируемые файлы или непроверенные записи индекса.",
        ));
    }
    if !output(&[
        "rev-list",
        "--max-count=1",
        "HEAD",
        "--branches",
        "--tags",
        "--not",
        "--remotes",
    ])?
    .is_empty()
        || !output(&["stash", "list", "--format=%H"])?.is_empty()
    {
        return Err(io::Error::other(
            "Есть локальные коммиты или stash, сохранность которых не подтверждена удалёнными ссылками Git.",
        ));
    }
    output(&["show-ref", "--head"])
}
fn proof(s: &Snapshot, p: &Project, home: &Path) -> io::Result<String> {
    let root = &p.path;
    s.check_bounds(p, home)?;
    let refs = check_git(root)?;
    if Activity::observe()?.uses(root) {
        return Err(io::Error::other(
            "Процесс использует файлы или рабочую папку проекта.",
        ));
    }
    crate::docker::check_project(root)?;
    let (sources, repos) = s.sources()?;
    if repos.iter().any(|r| r != root && r.starts_with(root)) {
        return Err(io::Error::other("Внутри есть вложенный репозиторий Git."));
    }
    // A whole checkout goes on an agent's request, with no place for a caution: what another
    // project's manifest only mentions stops it as what one proves does.
    let found = libraries::evidence(sources.files.iter().map(PathBuf::as_path), root, &[]);
    if let Some(file) = &found.dependant {
        let folder = file.parent().unwrap_or(file);
        return Err(io::Error::other(format!(
            "На папку ссылается другой проект · {}",
            folder.display()
        )));
    }
    if let Some((file, mention)) = found.mentions.first() {
        let (file, word) = (file.display(), &mention.word);
        return Err(io::Error::other(if mention.built {
            format!(
                "В {file} путь, собранный из переменных, заканчивается именем этой папки: «{word}»."
            )
        } else {
            format!("В {file} упоминается путь к этой папке: «{word}».")
        }));
    }
    if let Some(file) = found.unread.first() {
        return Err(io::Error::other(format!(
            "Манифест {} не читается: ссылки из него не проверены.",
            file.display()
        )));
    }
    if check_git(root)? != refs {
        return Err(io::Error::other(
            "Состояние Git изменилось во время проверки.",
        ));
    }
    Ok(digest(&serde_json::to_vec(&(
        "retire-v2",
        &s.shape,
        &p.id,
        root,
        cleanup::metadata_stamp(root)?,
        refs,
    ))?))
}
pub fn preview(file: &Path, scan: &str, id: &str, home: &Path) -> io::Result<Preview> {
    let snapshot = Snapshot::load(file, scan)?;
    let project = snapshot.project(id)?;
    Ok(match proof(&snapshot, project, home) {
        Ok(token) => {
            let root = project.path.as_path();
            let bytes = disk::measure_group(root, &[root])
                .first()
                .and_then(|(_, (size, partial))| (!partial).then_some(*size));
            Preview { bytes, token:Some(token),reason:"Чистая основная копия Git, локальные ссылки на удалённые ветки проверены. Активных процессов, подключений Docker и внешних зависимостей в проверенной области не найдено.".into() }
        }
        Err(e) => Preview {
            bytes: None,
            token: None,
            reason: e.to_string(),
        },
    })
}
pub fn apply(file: &Path, scan: &str, id: &str, home: &Path, token: &str) -> io::Result<Outcome> {
    let snapshot = Snapshot::load(file, scan)?;
    let project = snapshot.project(id)?;
    if proof(&snapshot, project, home)? != token {
        return Err(io::Error::other("Папка проекта изменилась после выбора."));
    }
    recycle(project.path.clone())
}
#[cfg(target_os = "macos")]
fn recycle(path: PathBuf) -> io::Result<Outcome> {
    let target = cleanup::mac_trash(&path)?;
    Ok(Outcome::single(path, target))
}
#[cfg(not(target_os = "macos"))]
fn recycle(_: PathBuf) -> io::Result<Outcome> {
    Err(io::Error::other(
        "Системная Корзина пока доступна на macOS.",
    ))
}
