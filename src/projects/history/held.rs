//! What holds a store, so that nothing may be done with it now, and what lifts it.

use super::{Depth, Prospect, git::Repo, guard::ASIDE};
use crate::host::Activity;
use std::{fs, io, path::Path, time::Duration};

/// Unfinished operations, as `worktrees.rs` lists their markers, with what ends each one.
const MARKERS: [(&str, &str, &str); 8] = [
    (
        "MERGE_HEAD",
        "Не завершено слияние Git",
        "Завершите или отмените его (git merge --abort)",
    ),
    (
        "CHERRY_PICK_HEAD",
        "Не завершён перенос коммита (cherry-pick)",
        "Завершите или отмените его (git cherry-pick --abort)",
    ),
    (
        "REVERT_HEAD",
        "Не завершена отмена коммита (revert)",
        "Завершите или отмените её (git revert --abort)",
    ),
    (
        "rebase-apply",
        "Не завершено перебазирование (rebase)",
        "Завершите или отмените его (git rebase --abort)",
    ),
    (
        "rebase-merge",
        "Не завершено перебазирование (rebase)",
        "Завершите или отмените его (git rebase --abort)",
    ),
    (
        "BISECT_START",
        "Идёт поиск коммита (bisect)",
        "Завершите его (git bisect reset)",
    ),
    (
        "sequencer",
        "Не завершена серия cherry-pick или revert",
        "Завершите или отмените её",
    ),
    (
        "index.lock",
        "Индекс Git занят другой программой (index.lock)",
        "Дождитесь её окончания, а если Git не запущен, удалите index.lock",
    ),
];
/// Git leaves `gc.pid` behind when a run is killed; it trusts one only this long.
const GC_PID: Duration = Duration::from_secs(12 * 60 * 60);

/// Why nothing may be done with the store now, and what lifts it.
pub(super) struct Block {
    pub reason: String,
    pub lift: String,
}
impl Block {
    pub fn new(reason: impl Into<String>, lift: &str) -> Self {
        Self {
            reason: reason.into(),
            lift: lift.into(),
        }
    }
    pub fn unknown() -> Self {
        Self::new(
            "Git не ответил вовремя, и состояние хранилища не проверено",
            "Повторите позже",
        )
    }
    pub fn busy() -> Self {
        Self::new(
            "QtClean уже работает с этим хранилищем",
            "Дождитесь окончания",
        )
    }
    /// One sentence for the owner: the reason, then what lifts it.
    pub fn sentence(&self) -> String {
        let mut lift = self.lift.chars();
        let first = lift.next().into_iter().flat_map(char::to_lowercase);
        let lift: String = first.chain(lift).collect();
        format!("{}: {lift}.", self.reason)
    }
    pub fn refusal(self) -> Prospect {
        Prospect::Refused {
            refused: self.reason,
            lift: self.lift,
        }
    }
}

/// What holds the store, if anything. A question that got no answer holds it too. Only a full
/// look asks which processes have files of the store open.
pub(super) fn held(repo: &Repo, depth: Depth) -> Option<Block> {
    holds(repo, depth).unwrap_or_else(|_| Some(Block::unknown()))
}
fn holds(repo: &Repo, depth: Depth) -> io::Result<Option<Block>> {
    // The whole boundary lies aside: the store looks deeper than it is. Every operation puts
    // it back before it asks this.
    if repo.common.join(ASIDE).exists() {
        let reason = "Возврат истории был прерван";
        return Ok(Some(Block::new(
            reason,
            "Нажмите «Вернуть историю» ещё раз",
        )));
    }
    for (admin, place) in repo.admins() {
        let marked = MARKERS
            .iter()
            .find(|(marker, ..)| admin.join(marker).exists());
        if let Some((_, reason, lift)) = marked {
            return Ok(Some(Block::new(format!("{reason}{place}"), lift)));
        }
    }
    let checkouts = repo.checkouts()?;
    // Git counts the HEAD and the index of a checkout only while it remembers the checkout.
    if let Some(away) = checkouts.iter().find(|checkout| checkout.prunable) {
        let reason = format!(
            "Копия {} недоступна: возможно, она на отключённом диске",
            away.path.display()
        );
        let lift = "Подключите диск с ней, а если копии больше нет, выполните git worktree prune";
        return Ok(Some(Block::new(reason, lift)));
    }
    if packing(&repo.common) {
        let reason = "Git уже упаковывает это хранилище (git gc)";
        return Ok(Some(Block::new(reason, "Дождитесь окончания")));
    }
    let keys = r"^(extensions\.partialclone|remote\..*\.promisor)$";
    let partial = repo.maybe(&["config", "--get-regexp", keys])?;
    let promised = partial.as_deref().unwrap_or_default().lines().any(|line| {
        let value = line.split_once(' ').map_or("", |(_, value)| value);
        !["false", "no", "off", "0"].contains(&value.trim())
    });
    if promised {
        let reason = "Это частичный клон: часть объектов есть только на сервере";
        return Ok(Some(Block::new(reason, "Сделайте полный клон репозитория")));
    }
    let hook = repo.maybe(&["config", "--get-all", "gc.recentObjectsHook"])?;
    if hook.is_some_and(|hook| !hook.trim().is_empty()) {
        let reason = "В настройках хранилища задан gc.recentObjectsHook: упаковка запустила бы \
                      эту программу";
        let lift = "Удалите настройку (git config --unset-all gc.recentObjectsHook)";
        return Ok(Some(Block::new(reason, lift)));
    }
    let replaced = [
        "for-each-ref",
        "--count=1",
        "--format=%(refname)",
        "refs/replace/",
    ];
    if !repo.ask(&replaced)?.trim().is_empty() {
        let reason = "В хранилище есть замены коммитов (refs/replace)";
        return Ok(Some(Block::new(reason, "Удалите их (git replace -d)")));
    }
    if repo.common.join("info/grafts").exists() {
        let reason = "В хранилище есть файл info/grafts";
        let lift = "Замените его (git replace --convert-graft-file) или удалите";
        return Ok(Some(Block::new(reason, lift)));
    }
    if depth == Depth::Full {
        let Ok(activity) = Activity::observe() else {
            let reason = "Не удалось проверить, какие программы открыли файлы хранилища";
            return Ok(Some(Block::new(reason, "Повторите позже")));
        };
        let places = [repo.root.as_path(), repo.common.as_path()].into_iter();
        let places = places.chain(checkouts.iter().map(|checkout| checkout.path.as_path()));
        if let Some(name) = places.filter_map(|place| activity.user(place)).next() {
            let reason = format!("Хранилище использует работающий процесс «{name}»");
            return Ok(Some(Block::new(reason, "Закройте его и повторите")));
        }
    }
    Ok(None)
}

/// A `gc.pid` that is recent and names a process that is alive.
fn packing(common: &Path) -> bool {
    let file = common.join("gc.pid");
    let recent = fs::metadata(&file)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age < GC_PID);
    let pid = fs::read_to_string(&file).ok().and_then(|text| {
        let first = text.split_whitespace().next()?;
        first.parse::<u32>().ok()
    });
    recent && pid.is_some_and(crate::host::alive)
}
