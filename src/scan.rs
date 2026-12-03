use crate::{
    catalog::Catalog,
    disk, docker,
    host::Activity,
    model::{Finding, Report},
    worktrees,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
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
fn discover(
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

fn measure_all(rows: Vec<Finding>, roots: &[PathBuf], home: &Path) -> Vec<Finding> {
    let paths: HashSet<_> = rows
        .iter()
        .filter_map(|f| f.measurable_at(home, roots))
        .filter(|p| disk::physical(p))
        .collect();
    let mut jobs: HashMap<&Path, Vec<&Path>> = HashMap::new();
    for p in &paths {
        let outer = p.ancestors().filter(|a| paths.contains(a)).last().unwrap();
        jobs.entry(outer).or_default().push(p);
    }
    let jobs: Vec<_> = jobs.into_iter().collect();
    let next = AtomicUsize::new(0);
    let measured: HashMap<_, _> = thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..jobs.len().min(3) {
            workers.push(scope.spawn(|| {
                let mut parts = Vec::new();
                while let Some((outer, members)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    parts.extend(
                        disk::measure_group(outer, members)
                            .into_iter()
                            .map(|(p, usage)| (p.to_owned(), usage)),
                    );
                }
                parts
            }));
        }
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    rows.into_iter()
        .map(|f| {
            match f
                .measurable_at(home, roots)
                .and_then(|p| measured.get(p))
                .copied()
            {
                Some((n, partial)) => f.measured(n, partial),
                None => f,
            }
        })
        .collect()
}

pub fn run(
    home: &Path,
    selected: &[PathBuf],
    rules: Option<&Path>,
    quick: bool,
    workspace_only: bool,
    include_docker: bool,
) -> io::Result<Report> {
    let catalog = Catalog::load(rules)?;
    let mut roots = Vec::new();
    let mut warnings = Vec::new();
    if selected.is_empty() {
        for path in [
            "Work",
            ".codex/worktrees",
            ".claude/worktrees",
            ".cursor/worktrees",
        ] {
            let p = home.join(path);
            if disk::physical(&p) && p.is_dir() {
                roots.push(p);
            }
        }
    } else {
        for p in selected {
            let p = p.canonicalize()?;
            if !p.is_dir() || p.to_str().is_none() {
                return Err(io::Error::other("нужен доступный каталог"));
            }
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    if !quick && roots.is_empty() {
        warnings
            .push("Выберите папку проектов для поиска рабочих копий и результатов сборки.".into());
    }
    let mut index = crate::projects::Index::default();
    let mut rows = thread::scope(|scope| {
        let daemon =
            (include_docker && !workspace_only).then(|| scope.spawn(|| docker::inventory(!quick)));
        let mut hits = if workspace_only {
            vec![]
        } else {
            catalog.home(home)
        };
        if !quick {
            let mut manifests = Vec::new();
            let repos = discover(&roots, &catalog, &mut manifests, &mut hits, &mut warnings);
            let activity = Activity::observe().ok();
            hits.extend(worktrees::inspect(
                &mut index,
                &repos,
                &roots,
                activity.as_ref(),
                &mut warnings,
            ));
            index.add_manifests(&manifests);
        }
        let mut rows = measure_all(hits, &roots, home);
        if let Some(task) = daemon {
            match task.join().unwrap() {
                Ok((v, note)) => {
                    rows.extend(v);
                    warnings.extend(note);
                }
                Err(e) => warnings.push(format!("Сводка локального Docker недоступна ({e}).")),
            }
        }
        rows
    });
    index.connect(&mut rows, &roots);
    if !quick
        && !workspace_only
        && let Err(e) = index.sessions(home, &roots, &mut rows)
    {
        warnings.push(format!("Индекс сессий Codex: {e}"));
    }
    Ok(Report::finish(
        catalog.revision(),
        quick,
        roots,
        index.finish(),
        rows,
        warnings,
    ))
}
