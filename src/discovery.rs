use crate::{catalog::Catalog, model::Finding};
use std::{
    collections::{HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
};

const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".build",
    ".next",
    ".turbo",
    ".venv",
    "venv",
    "Pods",
    "vendor",
    "__pycache__",
    "dist",
    "build",
    ".cache",
    ".pnpm",
    "coverage",
    ".terraform",
    "wp-content",
    "public",
    "assets",
    "uploads",
    "backups",
    "backup",
    "data",
    "storage",
    ".migration-private",
    ".Trash",
    "xcuserdata",
    ".yarn",
    "db",
    "mysql",
    "recovery",
    "disaster-recovery",
    "local-backups",
    "objects",
    ".gradle",
];
pub(crate) fn discover(
    roots: &[PathBuf],
    catalog: &Catalog,
    manifests: &mut Vec<PathBuf>,
    hits: &mut Vec<Finding>,
    warnings: &mut Vec<String>,
) -> Vec<PathBuf> {
    let mut queue: VecDeque<_> = roots.iter().map(|p| (p.clone(), 0)).collect();
    let mut seen = HashSet::new();
    let mut repos = Vec::new();
    let mut unreadable = 0;
    let mut depth_limited = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        if seen.len() > 120_000 {
            warnings
                .push("Поиск достиг лимита в 120 000 папок. Выберите более узкий корень.".into());
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            unreadable += 1;
            continue;
        };
        let mut names = HashSet::new();
        let mut children = Vec::new();
        for entry in entries {
            let Ok(e) = entry else {
                unreadable += 1;
                continue;
            };
            let Ok(name) = e.file_name().into_string() else {
                unreadable += 1;
                continue;
            };
            if name == ".git" && e.file_type().is_ok_and(|t| t.is_dir() || t.is_file()) {
                repos.push(dir.clone());
            }
            if !SKIP.contains(&name.as_str()) && e.file_type().is_ok_and(|t| t.is_dir()) {
                let bucket = dir.ends_with(".local") || dir.ends_with(".runtime");
                if !bucket || name.contains("worktree") || name.starts_with("design-preview") {
                    children.push(e.path());
                }
            }
            names.insert(name);
        }
        if dir
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == ".worktrees" || n == "worktrees" || n.ends_with("-worktrees"))
            && !names.contains(".git")
            && [
                "Cargo.toml",
                "package.json",
                "pyproject.toml",
                "Package.swift",
                "go.mod",
            ]
            .iter()
            .any(|n| names.contains(*n))
        {
            hits.push(Finding::new("worktree-folder","Папка среди рабочих копий",crate::model::Group::Worktrees,crate::model::Verdict::Protected,Some(&dir),vec!["Есть файлы проекта, но нет указателя .git. Здесь могут быть единственные исходники.".into()]));
        }
        if [
            "package.json",
            "Cargo.toml",
            "pyproject.toml",
            "go.mod",
            "Package.swift",
            "compose.yaml",
            "docker-compose.yml",
        ]
        .iter()
        .any(|name| names.contains(*name))
        {
            manifests.push(dir.clone());
        }
        catalog.project(&dir, &names, hits);
        if depth == 8 {
            depth_limited += usize::from(!children.is_empty());
        } else {
            queue.extend(children.into_iter().map(|p| (p, depth + 1)));
        }
    }
    if unreadable > 0 {
        warnings.push(format!("Недоступных записей при поиске: {unreadable}."));
    }
    if depth_limited > 0 {
        warnings.push(format!(
            "Поиск ограничен 8 уровнями. Папок с более глубокими подпапками: {depth_limited}."
        ));
    }
    repos.sort();
    repos
}

pub(crate) fn project_sources(roots: &[PathBuf]) -> io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut manifests = Vec::new();
    let mut warnings = Vec::new();
    let repos = discover(
        roots,
        &Catalog::load(None)?,
        &mut manifests,
        &mut Vec::new(),
        &mut warnings,
    );
    if !warnings.is_empty() {
        return Err(io::Error::other(format!(
            "Не удалось полностью перепроверить внешние зависимости. {}",
            warnings.join(" ")
        )));
    }
    Ok((manifests, repos))
}
