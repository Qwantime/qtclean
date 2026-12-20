mod changes;
mod memory;
use crate::{
    catalog::Catalog,
    disk, docker,
    host::Activity,
    model::{Finding, Report, Volume},
    worktrees,
};
use memory::Memory;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// With `QTCLEAN_TRACE` set, the time of every stage goes to stderr; stdout stays the report.
struct Trace {
    on: bool,
    began: Instant,
    mark: Instant,
}
impl Trace {
    fn start() -> Self {
        let now = Instant::now();
        Self {
            on: std::env::var_os("QTCLEAN_TRACE").is_some(),
            began: now,
            mark: now,
        }
    }
    fn print(&self, stage: &str, spent: Duration) {
        if self.on {
            eprintln!("qtclean trace: {stage} {} ms", spent.as_millis());
        }
    }
    /// The time since the previous stage ended.
    fn stage(&mut self, stage: &str) {
        self.print(stage, self.mark.elapsed());
        self.mark = Instant::now();
    }
    fn total(&self) {
        self.print("total", self.began.elapsed());
    }
}

/// Measures the findings. With a memory, a group that did not change since the last scan
/// keeps the size measured then, once the journal says so: before its measuring begins or
/// while it runs. Returns how many groups were recalled, of how many.
fn measure_all(
    rows: Vec<Finding>,
    roots: &[PathBuf],
    home: &Path,
    memory: Option<Memory>,
) -> (Vec<Finding>, (usize, usize)) {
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
    let mut measured: HashMap<PathBuf, (u64, bool)> = HashMap::new();
    let mut groups = Vec::new();
    for (outer, members) in &jobs {
        match memory.as_ref().and_then(|m| m.recall(outer, members)) {
            Some(known) => {
                measured.extend(known.into_iter().map(|(p, usage)| (p.to_owned(), usage)))
            }
            None => groups.push((*outer, members.as_slice())),
        }
    }
    // The journal may answer while the rest is measured: a group it clears is left to the memory.
    let known = memory.as_ref();
    let spared = |outer: &Path| {
        known.is_some_and(|m| {
            jobs.get(outer)
                .is_some_and(|ms| m.recall(outer, ms).is_some())
        })
    };
    let bounds = disk::Bounds {
        spared: Some(&spared),
        ..disk::Bounds::default()
    };
    let mut recalled = (jobs.len() - groups.len(), jobs.len());
    for ((outer, members), sizes) in groups.iter().zip(disk::measure_within(&groups, &bounds)) {
        let sizes = sizes.or_else(|| {
            recalled.0 += 1;
            known.and_then(|m| m.recall(outer, members))
        });
        measured.extend(
            sizes
                .into_iter()
                .flatten()
                .map(|(p, usage)| (p.to_owned(), usage)),
        );
    }
    // A memory that cannot be written costs the next scan its time, not this one its answer.
    if let Some(memory) = memory {
        let _ = memory.keep(&measured);
    }
    let rows = rows
        .into_iter()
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
        .collect();
    (rows, recalled)
}

/// `memory` names a folder that keeps sizes between scans, and whether this scan measures
/// everything anyway. With it a scan measures again only what changed on disk.
pub fn run(
    home: &Path,
    selected: &[PathBuf],
    rules: Option<&Path>,
    quick: bool,
    workspace_only: bool,
    include_docker: bool,
    memory: Option<(&Path, bool)>,
) -> io::Result<Report> {
    let mut trace = Trace::start();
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
    // The journal is marked before anything is looked at: a change during this scan is
    // then a change after it.
    let memory = memory.map(|(folder, fresh)| Memory::open(folder, home, &roots, fresh));
    trace.stage("memory");
    let mut index = crate::projects::Index::default();
    let mut manifests = Vec::new();
    let mut sources = crate::model::Sources::default();
    let mut rows = thread::scope(|scope| {
        let daemon = (include_docker && !workspace_only).then(|| {
            scope.spawn(|| {
                let began = Instant::now();
                (docker::inventory(!quick), began.elapsed())
            })
        });
        let mut hits = if workspace_only {
            vec![]
        } else {
            catalog.home(home)
        };
        trace.stage("rules");
        if !quick {
            let repos = crate::discovery::discover(
                &roots,
                &catalog,
                &mut manifests,
                &mut sources,
                &mut hits,
                &mut warnings,
            );
            trace.stage("discovery");
            let activity = Activity::observe().ok();
            trace.stage("activity");
            hits.extend(worktrees::inspect(
                &mut |checkout, primary| index.register(checkout, primary),
                &repos,
                &roots,
                activity.as_ref(),
                &mut warnings,
            ));
            trace.stage("worktrees");
            index.add_manifests(&manifests);
            hits.extend(crate::projects::libraries::inspect(
                &manifests,
                &mut warnings,
            ));
            trace.stage("libraries");
        }
        let (mut rows, (recalled, groups)) = measure_all(hits, &roots, home, memory);
        trace.stage(&format!(
            "measuring ({recalled} of {groups} groups recalled)"
        ));
        if let Some(task) = daemon {
            let (inventory, spent) = task.join().unwrap();
            // Docker runs beside the stages above; only the wait for it adds to the total.
            trace.print("docker", spent);
            trace.stage("docker wait");
            match inventory {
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
    trace.stage("linking");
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
    trace.stage("sessions");
    let unlisted = index.keep_placed(home, &roots);
    let report = Report::finish(
        catalog.revision(),
        quick,
        roots,
        (manifests, sources),
        (index.finish(), unlisted),
        rows,
        warnings,
    )
    .with_volume(disk::volume(home).map(|(total, free)| Volume { total, free }));
    trace.stage("report");
    trace.total();
    Ok(report)
}
