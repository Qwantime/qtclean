use crate::{
    catalog::Catalog,
    disk, docker,
    host::Activity,
    model::{Finding, Report},
    worktrees,
};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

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
    let mut manifests = Vec::new();
    let mut rows = thread::scope(|scope| {
        let daemon =
            (include_docker && !workspace_only).then(|| scope.spawn(|| docker::inventory(!quick)));
        let mut hits = if workspace_only {
            vec![]
        } else {
            catalog.home(home)
        };
        if !quick {
            let repos = crate::discovery::discover(
                &roots,
                &catalog,
                &mut manifests,
                &mut hits,
                &mut warnings,
            );
            let activity = Activity::observe().ok();
            hits.extend(worktrees::inspect(
                &mut index,
                &repos,
                &roots,
                activity.as_ref(),
                &mut warnings,
            ));
            index.add_manifests(&manifests);
            hits.extend(crate::projects::libraries::inspect(
                &manifests,
                &mut warnings,
            ));
        }
        let mut rows = measure_all(hits, &roots, home);
        if let Some(task) = daemon {
            match task.join().unwrap() {
                Ok((v, note)) => {
                    rows.extend(v);
                    warnings.extend(note);
                }
                // Without a Docker client there is nothing to report.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) if e.kind() == io::ErrorKind::NotConnected => warnings.push(
                    "Docker не запущен. Виден только размер его диска, а привязки папок к \
                     контейнерам не проверяются. Запустите Docker Desktop и повторите проверку."
                        .into(),
                ),
                Err(e) => warnings.push(format!("Сводка локального Docker недоступна: {e}")),
            }
        }
        rows
    });
    index.connect(&mut rows, &roots);
    if !quick
        && !workspace_only
        && let Err(e) = index.sessions(home, &roots, &mut rows)
    {
        warnings.push(format!("Индекс сессий Codex не прочитан: {e}"));
    }
    if !quick
        && !workspace_only
        && let Err(e) = index.claude_sessions(home, &roots, &mut rows)
    {
        warnings.push(format!("Сессии Claude Code не прочитаны: {e}"));
    }
    Ok(Report::finish(
        catalog.revision(),
        quick,
        roots,
        manifests,
        index.finish(),
        rows,
        warnings,
    ))
}
