//! One look at the store: what it holds, what holds it, and whether its history may be cut and
//! where the history would stay.

use super::{
    Depth, Note, Prospect, Store, Way,
    git::{Checkout, Repo, SERVER, UPLOAD_PACK, size},
    guard::Lock,
    held::{Block, held},
    share::{borrower, borrowing, elsewhere},
};
use crate::projects::vault;
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

const NOWHERE: &str = "Истории нет ни на сервере, ни в архиве";
const NOWHERE_LIFT: &str = "Отправьте ветки на сервер или настройте архив";
const REFLOG: &str = "Коммиты, которые помнит только журнал reflog, удалятся.";

/// The look the board asks for. It writes nothing: a boundary that a stopped restore left
/// aside holds the store until an operation puts it back.
pub(super) fn look(
    repo: &Repo,
    config: &Path,
    depth: Depth,
    others: &[PathBuf],
) -> io::Result<Store> {
    let (mut store, _) = survey(repo, config, depth, others)?;
    if Lock::busy(repo) {
        let busy = Block::busy();
        store.held = Some(busy.sentence());
        store.can_shallow = busy.refusal();
    }
    Ok(store)
}

/// Everything about the store, the decision included, and the tips that decision was made
/// for: on the server's way they are exactly where the boundary may be drawn. `others` are the
/// other projects, whose stores may take objects from this one.
pub(super) fn survey(
    repo: &Repo,
    config: &Path,
    depth: Depth,
    others: &[PathBuf],
) -> io::Result<(Store, Vec<String>)> {
    let counted = repo.ask(&["count-objects", "-v"]).ok();
    let field = |key: &str| {
        let lines = counted.as_deref().unwrap_or_default().lines();
        lines
            .filter_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
            .find_map(|value| value.trim().parse::<u64>().ok())
    };
    let number = |args: &[&str]| repo.ask(args).ok()?.trim().parse::<u64>().ok();
    let checkouts = repo.checkouts().ok();
    let tips = checkouts.as_deref().and_then(|c| repo.tips(c).ok());
    let held = held(repo, depth);
    let shallow = repo.ask(&["rev-parse", "--is-shallow-repository"]);
    let unpushed = [
        "rev-list",
        "--count",
        "--branches",
        "--tags",
        "--not",
        "--remotes",
    ];
    let mut store = Store {
        bytes: size(&repo.common),
        loose: field("count"),
        packs: field("packs"),
        garbage_bytes: field("size-garbage").map(|kib| kib * 1024),
        commits: number(&["rev-list", "--count", "--all"]),
        tips: tips.as_ref().map(Vec::len),
        shallow: shallow.ok().map(|answer| answer.trim() == "true"),
        remote: repo.remote(),
        pushed: number(&unpushed).map(|count| count == 0),
        stashes: repo.stashes().ok(),
        held: held.as_ref().map(Block::sentence),
        cut: Note::read(&repo.common)?,
        can_shallow: Block::unknown().refusal(),
    };
    let known = (checkouts.as_deref(), tips.as_deref());
    let asked = Asked {
        config,
        depth,
        others,
    };
    store.can_shallow =
        prospect(repo, &store, held, known, asked).unwrap_or_else(|| Block::unknown().refusal());
    Ok((store, tips.unwrap_or_default()))
}

/// What the decision may ask beyond the repository.
struct Asked<'a> {
    config: &'a Path,
    depth: Depth,
    others: &'a [PathBuf],
}

/// Whether the history may be cut and where it would stay: the server is asked first, then
/// the archive. A quick look asks neither and says which way it would take. `None` when Git
/// did not answer something the decision needs.
fn prospect(
    repo: &Repo,
    store: &Store,
    held: Option<Block>,
    (checkouts, tips): (Option<&[Checkout]>, Option<&[String]>),
    asked: Asked,
) -> Option<Prospect> {
    let refuse = |reason: &str, lift: &str| Some(Block::new(reason, lift).refusal());
    if let Some(block) = held {
        return Some(block.refusal());
    }
    if store.shallow? {
        return match store.cut {
            Some(_) => refuse("История этого хранилища уже обрезана", "Сначала верните её"),
            None => refuse(
                "Это неглубокая копия: истории в ней уже нет",
                "Получите историю командой git fetch --unshallow",
            ),
        };
    }
    if store.stashes? > 0 {
        return refuse(
            "Есть stash, а ему нужны его родительские коммиты",
            "Примените или удалите stash",
        );
    }
    if borrowing(repo) {
        return refuse(
            "Хранилище берёт объекты из другого хранилища (objects/info/alternates)",
            "Выполните git repack -a -d и удалите .git/objects/info/alternates",
        );
    }
    if let Some(borrower) = borrower(repo, asked.others) {
        return refuse(
            &format!(
                "Проект {} берёт объекты из этого хранилища (git clone --shared)",
                borrower.display()
            ),
            "Сначала выполните в нём git repack -a -d и удалите .git/objects/info/alternates",
        );
    }
    for linked in checkouts?.iter().skip(1).filter(|c| c.detached) {
        let Some(head) = &linked.head else { continue };
        let reaching = [
            "for-each-ref",
            "--count=1",
            "--format=%(refname)",
            "--contains",
            head,
        ];
        if repo.ask(&reaching).ok()?.trim().is_empty() {
            return refuse(
                &format!(
                    "Копия {} стоит на коммите, до которого не доходит ни одна ветка или тег",
                    linked.path.display()
                ),
                "Создайте там ветку или переключите копию на ветку",
            );
        }
    }
    let tips = tips?;
    if tips.is_empty() {
        return refuse("В хранилище нет ни одной ветки или тега", "Обрезать нечего");
    }
    let quick = asked.depth == Depth::Quick;
    if let (Some(true), Some(remote)) = (store.pushed, &store.remote)
        && repo.url(remote).is_some_and(|url| elsewhere(repo, &url))
        && (quick || kept_by(repo, remote, tips))
    {
        let note = match quick {
            true => format!(
                "История останется на сервере {remote}; обрезка возможна после проверки \
                 сервера. {REFLOG}"
            ),
            false => format!(
                "Вся история есть на сервере {remote}: её можно вернуть кнопкой «Вернуть \
                 историю» или командой git fetch --unshallow. {REFLOG}"
            ),
        };
        let way = Way::Remote;
        return Some(Prospect::Allowed { way, note });
    }
    let archived = match quick {
        true => vault::glance(asked.config).configured,
        false => vault::readiness(asked.config).reachable,
    };
    if archived {
        let note = match quick {
            true => format!(
                "История сохранится в архив одним файлом; обрезка возможна после проверки \
                 архива. {REFLOG}"
            ),
            false => format!(
                "Перед обрезкой вся история сохранится в архив одним файлом: её можно вернуть \
                 кнопкой «Вернуть историю». {REFLOG}"
            ),
        };
        let way = Way::Bundle;
        return Some(Prospect::Allowed { way, note });
    }
    refuse(NOWHERE, NOWHERE_LIFT)
}

/// The server still has the history: it answers, and every tip is a commit it lists or an
/// ancestor of one that this Mac has too. Then `git fetch --unshallow` from it lifts every cut.
fn kept_by(repo: &Repo, remote: &str, tips: &[String]) -> bool {
    let listing = ["ls-remote", UPLOAD_PACK, "--heads", "--tags", remote];
    let Ok(listed) = repo.step(&listing, None, SERVER) else {
        return false;
    };
    let ids: Vec<&str> = listed
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    covered(repo, tips, &ids, SERVER).unwrap_or(false)
}

/// Every tip is one of the listed commits, tags peeled, or an ancestor of one that is here.
pub(super) fn covered(
    repo: &Repo,
    tips: &[String],
    listed: &[&str],
    limit: Duration,
) -> io::Result<bool> {
    let asked: String = listed.iter().map(|id| format!("{id}^{{}}\n")).collect();
    let check = ["cat-file", "--batch-check=%(objectname) %(objecttype)"];
    let types = repo.step(&check, Some(asked.as_bytes()), limit)?;
    let known: Vec<&str> = types
        .lines()
        .filter_map(|line| line.strip_suffix(" commit"))
        .collect();
    if known.is_empty() {
        return Ok(tips.is_empty());
    }
    let mut walk: String = tips.iter().map(|tip| format!("{tip}\n")).collect();
    walk.extend(known.iter().map(|id| format!("^{id}\n")));
    let outside = repo.step(
        &["rev-list", "--count", "--stdin"],
        Some(walk.as_bytes()),
        limit,
    )?;
    Ok(outside.trim() == "0")
}
