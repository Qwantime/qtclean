use crate::{
    catalog::Catalog,
    host::each,
    model::{Finding, Sources},
};
use std::{
    collections::HashSet,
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

/// What the search needs from one directory, read apart from every other one.
struct Listing {
    names: HashSet<String>,
    children: Vec<PathBuf>,
    repo: bool,
    lost: usize,
}
impl Listing {
    fn read(dir: &Path) -> Option<Self> {
        let mut found = Self {
            names: HashSet::new(),
            children: Vec::new(),
            repo: false,
            lost: 0,
        };
        for entry in fs::read_dir(dir).ok()? {
            let Ok(e) = entry else {
                found.lost += 1;
                continue;
            };
            let Ok(name) = e.file_name().into_string() else {
                found.lost += 1;
                continue;
            };
            if name == ".git" && e.file_type().is_ok_and(|t| t.is_dir() || t.is_file()) {
                found.repo = true;
            }
            if !SKIP.contains(&name.as_str()) && e.file_type().is_ok_and(|t| t.is_dir()) {
                let bucket = dir.ends_with(".local") || dir.ends_with(".runtime");
                if !bucket || name.contains("worktree") || name.starts_with("design-preview") {
                    found.children.push(e.path());
                }
            }
            found.names.insert(name);
        }
        Some(found)
    }
}

/// The manifests that make their folder a project of the inventory when no repository holds
/// it. The kinds a check before a removal searches are many more, and listed apart.
const MANIFESTS: [&str; 7] = [
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "go.mod",
    "Package.swift",
    "compose.yaml",
    "docker-compose.yml",
];

/// The manifests of every kind that may name a path to another project, read as text before a
/// removal.
const SOURCES: [&str; 18] = [
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "go.mod",
    "go.work",
    "Package.swift",
    "composer.json",
    "pnpm-workspace.yaml",
    "Pipfile",
    "Podfile",
    "Gemfile",
    "pubspec.yaml",
    "settings.gradle",
    "settings.gradle.kts",
    "deno.json",
    "deno.jsonc",
    "environment.yml",
    ".gitmodules",
];
/// A file of this name is a manifest the check before a removal searches.
fn source(name: &str) -> bool {
    let yaml = name.ends_with(".yml") || name.ends_with(".yaml");
    SOURCES.contains(&name)
        || (yaml && (name.starts_with("compose.") || name.starts_with("docker-compose.")))
        || (name.contains("requirements") && name.ends_with(".txt"))
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
}
/// The manifests in `dir` that the check before a removal searches, `names` being what it
/// holds: those of the kinds above, a `.cargo/config.toml`, the project file of an Xcode
/// project, the text files of a `requirements` folder.
fn sources_in(dir: &Path, names: &HashSet<String>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for name in names {
        let path = dir.join(name);
        if source(name) {
            found.push(path);
        } else if name == ".cargo" {
            found.push(path.join("config.toml"));
        } else if name.ends_with(".xcodeproj") {
            found.push(path.join("project.pbxproj"));
        } else if name == "requirements" {
            let listed = fs::read_dir(&path).into_iter().flatten().flatten();
            let texts = listed.map(|entry| entry.path());
            found.extend(texts.filter(|text| text.extension().is_some_and(|e| e == "txt")));
        }
    }
    found.retain(|file| file.is_file());
    found.sort();
    found
}
/// The manifests in `dir` that the check before a removal searches, read from it now: for an
/// inventory made before the scan listed them.
pub(crate) fn sources_of(dir: &Path) -> Vec<PathBuf> {
    Listing::read(dir).map_or_else(Vec::new, |listing| sources_in(dir, &listing.names))
}

pub(crate) fn discover(
    roots: &[PathBuf],
    catalog: &Catalog,
    manifests: &mut Vec<PathBuf>,
    sources: &mut Sources,
    hits: &mut Vec<Finding>,
    warnings: &mut Vec<String>,
) -> Vec<PathBuf> {
    let mut level = roots.to_vec();
    let mut seen = HashSet::new();
    let mut repos = Vec::new();
    let mut unreadable = 0;
    let mut depth_limited = 0;
    let mut full = false;
    for depth in 0..=8 {
        // Repeats and the limit are settled in the order of a queue; then the cores read the
        // whole level at once and the results are taken in that same order.
        let mut dirs = Vec::new();
        for dir in std::mem::take(&mut level) {
            if !seen.insert(dir.clone()) {
                continue;
            }
            if seen.len() > 120_000 {
                warnings.push(
                    "Поиск достиг лимита в 120 000 папок. Выберите более узкий корень.".into(),
                );
                full = true;
                break;
            }
            dirs.push(dir);
        }
        let listed = each(&dirs, |dir| Listing::read(dir));
        for (dir, listing) in dirs.iter().zip(listed) {
            let Some(Listing {
                names,
                children,
                repo,
                lost,
            }) = listing
            else {
                unreadable += 1;
                continue;
            };
            unreadable += lost;
            if repo {
                repos.push(dir.clone());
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
                hits.push(Finding::new("worktree-folder","Папка среди рабочих копий",crate::model::Group::Worktrees,crate::model::Verdict::Protected,Some(dir),vec!["Есть файлы проекта, но нет указателя .git. Здесь могут быть единственные исходники.".into()]));
            }
            if MANIFESTS.iter().any(|name| names.contains(*name)) {
                manifests.push(dir.clone());
            }
            sources.files.extend(sources_in(dir, &names));
            catalog.project(dir, &names, hits);
            if depth == 8 {
                depth_limited += usize::from(!children.is_empty());
            } else {
                level.extend(children);
            }
        }
        if full {
            break;
        }
    }
    (sources.deeper, sources.unreadable, sources.capped) = (depth_limited, unreadable, full);
    // A requirements file in a `requirements` folder is found from that folder and from the
    // one around it.
    sources.files.sort();
    sources.files.dedup();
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

/// The manifests a check before a removal searches and the repositories under `roots`, found
/// anew; an error when the search could not see everything.
pub(crate) fn project_sources(roots: &[PathBuf]) -> io::Result<(Sources, Vec<PathBuf>)> {
    let mut sources = Sources::default();
    let mut warnings = Vec::new();
    let repos = discover(
        roots,
        &Catalog::load(None)?,
        &mut Vec::new(),
        &mut sources,
        &mut Vec::new(),
        &mut warnings,
    );
    if !warnings.is_empty() {
        return Err(io::Error::other(format!(
            "Не удалось полностью перепроверить внешние зависимости. {}",
            warnings.join(" ")
        )));
    }
    Ok((sources, repos))
}
