use crate::{
    disk,
    host::{Activity, each, git},
    model::{Finding, Group, Object, Ticket, Verdict},
};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Checkout {
    path: PathBuf,
    head: String,
    branch: Option<String>,
    locked: bool,
    prunable: bool,
    bare: bool,
}
impl Checkout {
    /// Whether Git lists this record as the primary checkout of `main`, in either spelling.
    fn primary_of(&self, main: &Path) -> io::Result<()> {
        if self.path == main || self.path.canonicalize().ok().as_deref() == Some(main) {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "Git называет основной копией {}",
            self.path.display()
        )))
    }
    /// What the whole-project removal needs to know about a linked checkout.
    fn link(&self, primary: &Self, roots: &[PathBuf], activity: &Activity) -> Linked {
        let (verdict, facts) = self.classify(primary, roots, Some(activity));
        let removable = verdict == Verdict::Review && !disk::preserved(&self.path);
        Linked {
            path: self.path.clone(),
            ticket: removable.then(|| self.ticket(primary)),
            facts,
        }
    }
    fn read(record: &[u8]) -> io::Result<Self> {
        let mut row = Self::default();
        for field in record.split(|b| *b == 0) {
            let s = std::str::from_utf8(field).map_err(io::Error::other)?;
            let (key, val) = s.split_once(' ').unwrap_or((s, ""));
            match key {
                "worktree" => row.path = val.into(),
                "HEAD" => row.head = val.into(),
                "branch" => {
                    row.branch = Some(val.strip_prefix("refs/heads/").unwrap_or(val).into())
                }
                "locked" => row.locked = true,
                "prunable" => row.prunable = true,
                "bare" => row.bare = true,
                _ => {}
            }
        }
        if !row.path.is_absolute() {
            return Err(io::Error::other("неполная запись worktree"));
        }
        Ok(row)
    }
    fn finding(&self, main: &Self, roots: &[PathBuf], activity: Option<&Activity>) -> Finding {
        let (verdict, evidence) = self.classify(main, roots, activity);
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let finding = Finding::new(
            "git-worktree",
            &format!("Worktree · {name}"),
            Group::Worktrees,
            verdict,
            Some(&self.path),
            evidence,
        )
        .with_origin(&main.path, "worktree");
        if verdict == Verdict::Review && !disk::preserved(&self.path) {
            finding.with_ticket(self.ticket(main))
        } else {
            finding
        }
    }
    fn ticket(&self, main: &Self) -> Ticket {
        Ticket::new(
            Object::Worktree {
                main: main.path.clone(),
                path: self.path.clone(),
            },
            (&self.head, &self.branch, &main.head),
        )
    }
    fn classify(
        &self,
        main: &Self,
        roots: &[PathBuf],
        activity: Option<&Activity>,
    ) -> (Verdict, Vec<String>) {
        let mut facts = vec![
            self.branch
                .as_ref()
                .map_or_else(|| "Git: detached HEAD.".into(), |b| format!("Ветка: {b}")),
        ];
        let mut keep = |s: &str| {
            facts.push(s.into());
            (Verdict::Protected, std::mem::take(&mut facts))
        };
        if self.locked {
            return keep("Git установил блокировку worktree.");
        }
        if self.prunable {
            return keep(
                "Git пометил запись prunable. Рабочая папка может находиться на отключённом диске.",
            );
        }
        if !roots.iter().any(|r| self.path.starts_with(r)) {
            return keep("Путь находится за пределами выбранных корней.");
        }
        if !disk::physical(&self.path) {
            return keep("Папка недоступна или путь проходит через ссылку.");
        }
        if activity.is_none() {
            return keep("Не удалось установить, какие файлы открыты.");
        }
        if activity.is_some_and(|a| a.uses(&self.path)) {
            return keep("У процесса пользователя здесь рабочая папка или открытый файл.");
        }
        if self.branch.is_none() {
            return keep("Detached HEAD требует проверки доступности коммита.");
        }
        let Ok(raw) =
            git(&self.path, &["rev-parse", "--absolute-git-dir"]).and_then(|r| r.output())
        else {
            return keep("Метаданные Git недоступны.");
        };
        let Ok(admin) = std::str::from_utf8(&raw) else {
            return keep("Не удалось прочитать путь метаданных Git.");
        };
        let admin = Path::new(admin.trim_end_matches('\n'));
        if [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-apply",
            "rebase-merge",
            "BISECT_START",
            "sequencer",
            "index.lock",
        ]
        .iter()
        .any(|n| admin.join(n).exists())
        {
            return keep("В этой копии есть незавершённая операция Git.");
        }
        if self.path.join(".gitmodules").exists() {
            return keep("В рабочей копии есть подмодули.");
        }
        let Ok(flags) = git(&self.path, &["ls-files", "-v", "-z"]).and_then(|r| r.output()) else {
            return keep("Не удалось проверить флаги индекса Git.");
        };
        if flags.split(|b| *b == 0).any(|r| {
            r.first()
                .is_some_and(|b| b.is_ascii_lowercase() || *b == b'S')
        }) {
            return keep(
                "В индексе есть skip-worktree или assume-unchanged. Чистота копии не доказана.",
            );
        }
        let Ok(status) = git(
            &self.path,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--ignored=matching",
                "--untracked-files=normal",
                "--ignore-submodules=none",
            ],
        )
        .and_then(|r| r.output()) else {
            return keep("Не удалось проверить рабочие файлы Git.");
        };
        if !status.is_empty() {
            let rows: Vec<_> = status
                .split(|b| *b == 0)
                .filter(|r| !r.is_empty())
                .collect();
            if rows.iter().any(|r| r.starts_with(b"!!")) {
                facts.push("В копии есть игнорируемые файлы.".into());
            }
            if rows.iter().any(|r| r.starts_with(b"??")) {
                facts.push("В копии есть неотслеживаемые файлы.".into());
            }
            if rows
                .iter()
                .any(|r| !r.starts_with(b"??") && !r.starts_with(b"!!"))
            {
                facts.push("Есть изменения в отслеживаемых файлах или индексе.".into());
            }
            return (Verdict::Protected, facts);
        }
        if main.bare
            || !roots.iter().any(|r| main.path.starts_with(r))
            || !disk::physical(&main.path)
            || !git(
                &main.path,
                &["merge-base", "--is-ancestor", &self.head, "HEAD"],
            )
            .is_ok_and(|r| r.success())
        {
            return keep(
                "Не подтверждено включение HEAD в текущую вершину основной рабочей копии.",
            );
        }
        facts.extend(
            [
                "Рабочее дерево чистое, включая игнорируемые файлы.",
                "HEAD входит в историю основной рабочей копии.",
                "В момент проверки открытых файлов пользователя здесь не обнаружено.",
                "Кандидат на ручное удаление после подтверждения владельца.",
            ]
            .map(String::from),
        );
        (Verdict::Review, facts)
    }
}

fn registered(repo: &Path) -> io::Result<Vec<Checkout>> {
    let data = git(repo, &["worktree", "list", "--porcelain", "-z"]).and_then(|r| r.output());
    data.and_then(|bytes| {
        let mut records = Vec::new();
        let mut start = 0;
        for (end, pair) in bytes.windows(2).enumerate() {
            if pair == [0, 0] && end >= start {
                records.push(Checkout::read(&bytes[start..end])?);
                start = end + 2;
            }
        }
        if records.is_empty() {
            return Err(io::Error::other("Git вернул неполный список"));
        }
        Ok(records)
    })
}

/// A linked checkout and the ticket that removes it, when it is clean, merged and idle.
pub(crate) struct Linked {
    pub path: PathBuf,
    pub ticket: Option<Ticket>,
    /// What Git and the open files say about the checkout.
    pub facts: Vec<String>,
}
/// The linked checkouts of the repository whose primary checkout, or bare repository, is
/// `main`. If Git names another folder as the primary one the answer is an error: checkouts
/// that could not be listed must not read as none.
pub(crate) fn linked(
    main: &Path,
    roots: &[PathBuf],
    activity: &Activity,
) -> io::Result<Vec<Linked>> {
    let records = registered(main)?;
    let primary = &records[0];
    primary.primary_of(main)?;
    let linked = records.iter().skip(1);
    Ok(linked
        .map(|checkout| checkout.link(primary, roots, activity))
        .collect())
}

/// `register` learns every checkout with the primary one of its repository.
pub fn inspect(
    register: &mut dyn FnMut(&Path, &Path),
    repos: &[PathBuf],
    roots: &[PathBuf],
    activity: Option<&Activity>,
    warnings: &mut Vec<String>,
) -> Vec<Finding> {
    // Git answers for all repositories at once. The pass below keeps the order of a sequential
    // one and drops the answers it would not have asked for.
    let listed = each(repos, |repo| registered(repo));
    let mut seen = HashSet::new();
    // `None` holds the place of a linked copy until all of them are classified together.
    let mut hits = Vec::new();
    let mut linked = Vec::new();
    for (repo, records) in repos.iter().zip(&listed) {
        if seen.contains(repo) {
            continue;
        }
        register(repo, repo);
        let Ok(records) = records else {
            if disk::real_file(&repo.join(".git")) {
                hits.push(Some(Finding::new(
                    "git-unresolved",
                    "Git · недоступная рабочая копия",
                    Group::Worktrees,
                    Verdict::Protected,
                    Some(repo),
                    vec!["Есть указатель .git, но регистрацию проверить не удалось.".into()],
                )));
            } else {
                warnings.push(format!("Не удалось прочитать Git в {}", repo.display()));
            }
            continue;
        };
        for r in records {
            register(&r.path, &records[0].path);
            seen.insert(r.path.clone());
        }
        for r in records.iter().skip(1) {
            hits.push(None);
            linked.push((r, &records[0]));
        }
    }
    let mut classified = each(&linked, |(r, main)| r.finding(main, roots, activity)).into_iter();
    hits.into_iter()
        .filter_map(|hit| hit.or_else(|| classified.next()))
        .collect()
}

pub fn remove(ticket: &Ticket) -> io::Result<()> {
    let Object::Worktree { main, path } = &ticket.object else {
        return Err(io::Error::other("ожидается рабочая копия"));
    };
    let records = registered(main)?;
    let primary = records
        .first()
        .filter(|p| p.path == *main)
        .ok_or_else(|| io::Error::other("основная копия изменилась"))?;
    let checkout = records
        .iter()
        .skip(1)
        .find(|r| r.path == *path)
        .ok_or_else(|| io::Error::other("Git не подтвердил регистрацию копии"))?;
    crate::docker::check_mounts(&[path])?;
    let usage = Activity::observe()?;
    let finding = checkout.finding(primary, &[main.clone(), path.clone()], Some(&usage));
    if !finding.authorizes(ticket) {
        return Err(io::Error::other(
            "состояние рабочей копии изменилось. Проверьте её ещё раз",
        ));
    }
    git(
        main,
        &[
            "worktree",
            "remove",
            "--",
            path.to_str()
                .ok_or_else(|| io::Error::other("недопустимый путь"))?,
        ],
    )?
    .output()?;
    Ok(())
}
