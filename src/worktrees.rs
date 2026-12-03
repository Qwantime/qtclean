use crate::{
    disk,
    host::{Activity, git},
    model::{Finding, Group, Verdict},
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
        Finding::new(
            "git-worktree",
            &format!("Worktree · {name}"),
            Group::Worktrees,
            verdict,
            Some(&self.path),
            evidence,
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

pub fn inspect(
    repos: &[PathBuf],
    roots: &[PathBuf],
    activity: Option<&Activity>,
    warnings: &mut Vec<String>,
) -> Vec<Finding> {
    let mut seen = HashSet::new();
    let mut hits = Vec::new();
    for repo in repos {
        if seen.contains(repo) {
            continue;
        }
        let data = git(repo, &["worktree", "list", "--porcelain", "-z"]).and_then(|r| r.output());
        let records = data.and_then(|bytes| {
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
        });
        let Ok(records) = records else {
            if disk::real_file(&repo.join(".git")) {
                hits.push(Finding::new(
                    "git-unresolved",
                    "Git · недоступная рабочая копия",
                    Group::Worktrees,
                    Verdict::Protected,
                    Some(repo),
                    vec!["Есть указатель .git, но регистрацию проверить не удалось.".into()],
                ));
            } else {
                warnings.push(format!("Не удалось прочитать Git в {}", repo.display()));
            }
            continue;
        };
        for r in &records {
            seen.insert(r.path.clone());
        }
        hits.extend(
            records
                .iter()
                .skip(1)
                .map(|r| r.finding(&records[0], roots, activity)),
        );
    }
    hits
}
