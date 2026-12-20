//! Packing the store without losing anything, and cutting its history down to the tips once
//! that history is kept on the server or in the archive.
//!
//! The boundary is drawn at exactly the tips that were found kept: those the server confirmed,
//! or those read just before the bundle was written and found in it. A commit made later sits
//! above the boundary and stays, and so does every object written after the cut began.

use super::{
    BUNDLE, Cut, Depth, FOLDER, Moment, Note, Packed, Prospect, Way,
    git::{FSCK, LONG, Repo, attempt, size, step},
    guard::{Lock, draw, put_back},
    held::held,
    say,
    store::{covered, survey},
};
use crate::{
    model::{digest, now},
    projects::vault::{self, process::Watch},
};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(super) fn compact(root: &Path) -> io::Result<Packed> {
    let repo = Repo::own(root)?;
    let _stop = Watch::start();
    let _lock = Lock::take(&repo)?;
    put_back(&repo.common)?;
    if let Some(block) = held(&repo, Depth::Full) {
        return Err(io::Error::other(block.sentence()));
    }
    let before = size(&repo.common);
    let reachable = reachable(&repo)?;
    // A commit dropped by an amend or a reset stays a week, as Git keeps it by default for
    // three months; one that a branch, a tag or the stash reaches always stays. Checkouts that
    // Git cannot find are left to Git, which forgets them after three months.
    let gc = ["-c", "gc.reflogExpireUnreachable=7.days"];
    let gc = [&gc[..], &["gc", "--quiet", "--prune=7.days.ago"]].concat();
    repo.step(&gc, None, LONG)?;
    unchanged(&repo, &reachable)?;
    Ok(Packed {
        before,
        after: size(&repo.common),
    })
}

fn reachable(repo: &Repo) -> io::Result<BTreeSet<String>> {
    let listed = repo.step(&["rev-list", "--all"], None, LONG)?;
    Ok(listed.lines().map(str::to_owned).collect())
}
/// The commits reachable from all refs are exactly those of before, or the error names the
/// difference.
fn unchanged(repo: &Repo, before: &BTreeSet<String>) -> io::Result<()> {
    let now = reachable(repo)?;
    if now == *before {
        return Ok(());
    }
    let named = |ids: Vec<&String>| {
        let shown: Vec<&str> = ids
            .iter()
            .take(5)
            .map(|id| &id[..id.len().min(12)])
            .collect();
        let more = if ids.len() > shown.len() { ", …" } else { "" };
        format!("{} ({}{more})", ids.len(), shown.join(", "))
    };
    Err(io::Error::other(format!(
        "После упаковки изменился набор коммитов: пропало {}, появилось {}.",
        named(before.difference(&now).collect()),
        named(now.difference(before).collect()),
    )))
}

pub(super) fn shallow(
    root: &Path,
    config: &Path,
    others: &[PathBuf],
    confirmed: Way,
    progress: &mut (dyn Write + Send),
    meanwhile: &mut dyn FnMut(Moment),
) -> io::Result<Cut> {
    let repo = Repo::own(root)?;
    let _stop = Watch::start();
    let _lock = Lock::take(&repo)?;
    put_back(&repo.common)?;
    // Whatever is written from this second on stays, whoever writes it: so the second must be
    // a later one than that of the newest pack, or nothing in that pack could go.
    after_packs(&repo.common);
    let started = now();
    let (store, checked) = survey(&repo, config, Depth::Full, others)?;
    let way = match store.can_shallow {
        Prospect::Allowed { way, .. } => way,
        Prospect::Refused { refused, lift } => {
            return Err(io::Error::other(format!("{refused}. {lift}.")));
        }
    };
    // The owner confirmed where the history stays: another way is another plan.
    if way != confirmed {
        let (planned, now) = match confirmed {
            Way::Remote => (
                "история оставалась на сервере",
                "сервер не отвечает или не подтверждает её",
            ),
            Way::Bundle => ("история сохранялась в архив", "её подтверждает сервер"),
        };
        return Err(io::Error::other(format!(
            "Способ изменился: в плане {planned}, а сейчас {now}. Запросите план заново."
        )));
    }
    let before = size(&repo.common);
    let commits = repo.commits()?;
    meanwhile(Moment::Checked);
    let remote = store.remote.filter(|_| way == Way::Remote);
    let mut note = Note {
        time: started,
        way,
        url: remote.as_deref().and_then(|remote| repo.url(remote)),
        remote,
        archive: None,
        archive_id: None,
        snapshots: Vec::new(),
        commits,
        tips: checked,
    };
    if way == Way::Bundle {
        keep(&repo, config, &mut note, progress, meanwhile)?;
    }
    cut(&repo, &note, started, progress, meanwhile)?;
    Ok(Cut {
        way,
        before,
        after: size(&repo.common),
        commits_before: commits,
        snapshots: note.snapshots,
    })
}

/// Waits until the second in which the newest pack was written has passed, three seconds at
/// most, also for a pack whose time is ahead of the clock.
fn after_packs(common: &Path) {
    let packs = fs::read_dir(common.join("objects/pack"))
        .into_iter()
        .flatten();
    let packs = packs.flatten().filter(|entry| {
        let name = entry.file_name();
        name.to_str().is_some_and(|name| name.ends_with(".pack"))
    });
    let newest = packs
        .filter_map(|entry| entry.metadata().ok()?.modified().ok())
        .max();
    let Some(second) = newest.and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return;
    };
    let next = UNIX_EPOCH + Duration::from_secs(second.as_secs() + 1);
    if let Ok(wait) = next.duration_since(SystemTime::now()) {
        thread::sleep(wait.min(Duration::from_secs(3)));
    }
}

/// Saves the whole history into the archive as one bundle, a snapshot of this project, and
/// proves that it reads back. The note gets the tips the bundle holds.
fn keep(
    repo: &Repo,
    config: &Path,
    note: &mut Note,
    progress: &mut (dyn Write + Send),
    meanwhile: &mut dyn FnMut(Moment),
) -> io::Result<()> {
    let archive = vault::readiness(config);
    if !archive.reachable {
        let problem = archive.problem.unwrap_or_default();
        return Err(io::Error::other(format!("Архив недоступен. {problem}")));
    }
    let folder = fresh(&repo.common.join(FOLDER))?;
    let saved = bundle(repo, config, &folder, progress, meanwhile);
    let _ = fs::remove_dir_all(&folder);
    (note.tips, note.snapshots) = saved?;
    note.archive = archive.repo;
    note.archive_id = archive.id;
    Ok(())
}
fn bundle(
    repo: &Repo,
    config: &Path,
    folder: &Path,
    progress: &mut (dyn Write + Send),
    meanwhile: &mut dyn FnMut(Moment),
) -> io::Result<(Vec<String>, Vec<String>)> {
    let file = folder.join(BUNDLE);
    let file = file
        .to_str()
        .ok_or_else(|| io::Error::other("Путь к хранилищу Git записан не в UTF-8."))?;
    say(progress, "bundle");
    let tips = repo.tips(&repo.checkouts()?)?;
    repo.step(&["bundle", "create", "--quiet", file, "--all"], None, LONG)?;
    repo.step(&["bundle", "verify", "--quiet", file], None, LONG)?;
    let heads = repo.step(&["bundle", "list-heads", file], None, LONG)?;
    let listed: Vec<&str> = heads
        .lines()
        .filter_map(|line| line.split(' ').next())
        .collect();
    if !covered(repo, &tips, &listed, LONG)? {
        return Err(io::Error::other(
            "Пока писался файл истории, ветки сдвинулись назад, и в файле нет их прежних \
             вершин. Ничего не обрезано: повторите.",
        ));
    }
    meanwhile(Moment::Bundled);
    let saved = vault::keep_history(config, &repo.root, folder, progress)?;
    let ids = saved.ids();
    vault::prove(config, &ids)?;
    Ok((tips, ids.into_iter().map(str::to_owned).collect()))
}
/// An empty folder of QtClean's own at this path: what an interrupted run left there goes.
pub(super) fn fresh(folder: &Path) -> io::Result<PathBuf> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    fs::create_dir(folder)?;
    Ok(folder.to_path_buf())
}

/// Where each checkout's HEAD is and what its index holds: what the cut could change. The
/// working files are the owner's editor's, and a save there changes nothing of the store.
#[derive(PartialEq)]
struct Seen(Vec<(PathBuf, Option<String>, Option<String>)>);
impl Seen {
    fn now(repo: &Repo) -> io::Result<Self> {
        let mut seen = Vec::new();
        for checkout in repo.checkouts()? {
            if !checkout.path.is_dir() {
                continue;
            }
            // A branch without commits has no HEAD to show; Git that does not answer fails.
            let head = ["rev-parse", "--verify", "--quiet", "HEAD"];
            let head = attempt(&checkout.path, &head, None, LONG)?;
            let head = head.done.then_some(head.out);
            let index = ["ls-files", "--stage", "-z"];
            let index = match checkout.bare {
                true => None,
                false => Some(digest(step(&checkout.path, &index, None, LONG)?.as_bytes())),
            };
            seen.push((checkout.path, head, index));
        }
        Ok(Self(seen))
    }
    /// The store is whole as Git sees it and every checkout is as it was.
    fn check(&self, repo: &Repo) -> io::Result<()> {
        repo.step(&FSCK, None, LONG)?;
        if Self::now(repo)? != *self {
            return Err(io::Error::other("HEAD или индекс копии стали другими"));
        }
        Ok(())
    }
}

/// Writes the note and the boundary, checks, and only then lets Git drop what lies below the
/// boundary and was written before `started`. A failure before the drop takes the boundary
/// back: the history stays whole.
fn cut(
    repo: &Repo,
    note: &Note,
    started: u64,
    progress: &mut (dyn Write + Send),
    meanwhile: &mut dyn FnMut(Moment),
) -> io::Result<()> {
    let seen = Seen::now(repo)?;
    note.write(&repo.common)?;
    let undo = |why: io::Error, drawn: bool| {
        let shallow = repo.common.join("shallow");
        if drawn
            && let Err(e) = fs::remove_file(&shallow)
            && e.kind() != io::ErrorKind::NotFound
        {
            return io::Error::other(format!(
                "Проверка перед обрезкой не прошла: {why}. Граница истории осталась: файл \
                 shallow не удалось убрать ({e}). Git ничего не удалил, и вся история есть \
                 там, куда её сохранили: верните её кнопкой «Вернуть историю»."
            ));
        }
        let _ = Note::remove(&repo.common);
        io::Error::other(format!(
            "Проверка перед обрезкой не прошла: {why}. Ничего не потеряно: граница снята, \
             история на месте."
        ))
    };
    forget_graph(&repo.common)
        .and_then(|()| draw(&repo.common, &note.tips))
        .map_err(|why| undo(why, false))?;
    meanwhile(Moment::Drawn);
    say(progress, "check");
    seen.check(repo).map_err(|why| undo(why, true))?;
    say(progress, "gc");
    // A reflog entry or a loose object of the start's second or later stays.
    let reflog = format!("--expire=@{started}");
    let unreachable = format!("--expire-unreachable=@{started}");
    let prune = format!("--prune=@{}", started.saturating_sub(1));
    let expire = ["reflog", "expire", &reflog, &unreachable, "--all"];
    let pruned = repo
        .step(&expire, None, LONG)
        .and_then(|_| repo.step(&["gc", "--quiet", &prune], None, LONG))
        .and_then(|_| repo.step(&FSCK, None, LONG))
        .and_then(|_| match Seen::now(repo)? == seen {
            true => one(repo, &note.tips),
            // The owner moved HEAD or changed the index meanwhile; fsck found all of it.
            false => Ok(()),
        });
    pruned.map_err(|why| {
        let kept = match note.way {
            Way::Remote => "на сервере",
            Way::Bundle => "в архиве",
        };
        io::Error::other(format!(
            "История обрезана, но проверка после обрезки не прошла: {why}. Вся история есть \
             {kept}: верните её кнопкой «Вернуть историю»."
        ))
    })
}

/// Removes the commit-graph before the boundary is drawn. Git writes none in a shallow store
/// and keeps the one it wrote for the whole history, whose parents then disagree with the
/// boundary and whose commits go: `git fsck` calls the store broken. It is a cache that the
/// first packing after the history comes back writes again.
fn forget_graph(common: &Path) -> io::Result<()> {
    let info = common.join("objects/info");
    let gone = |done: io::Result<()>| match done {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    gone(fs::remove_file(info.join("commit-graph")))?;
    gone(fs::remove_dir_all(info.join("commit-graphs")))
}

/// A HEAD that is one of the tips has no history below it any more.
fn one(repo: &Repo, tips: &[String]) -> io::Result<()> {
    let head = repo.maybe(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
    if !head.is_some_and(|head| tips.iter().any(|tip| *tip == head.trim())) {
        return Ok(());
    }
    let count = repo.step(&["rev-list", "--count", "HEAD"], None, LONG)?;
    match count.trim() {
        "1" => Ok(()),
        count => Err(io::Error::other(format!(
            "у HEAD осталось коммитов: {count}, а не один"
        ))),
    }
}
