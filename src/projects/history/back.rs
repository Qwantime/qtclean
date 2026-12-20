//! Bringing the cut history back: from the server, or from the bundle in the archive.

use super::{
    BUNDLE, Depth, FOLDER, Note, Restored, Way,
    cut::fresh,
    git::{FETCH, FSCK, LONG, Repo, UPLOAD_PACK, attempt},
    guard::{ASIDE, Lock, boundary, draw, put_back},
    held::held,
    say,
};
use crate::projects::vault::{self, Destination, process::Watch};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

/// Refs that keep the objects of the bundle, or of a fetch by address, until the boundary is
/// gone.
const SCRATCH: &str = "refs/qtclean-history/";
/// What Git and ssh say when they would have asked for a login. A file that may not be
/// written is "Permission denied" too, but without ssh's list of methods after it.
const LOGIN: [&str; 7] = [
    "could not read username",
    "could not read password",
    "terminal prompts disabled",
    "authentication failed",
    "permission denied (",
    "host key verification failed",
    "askpass",
];

fn login(errors: &str) -> bool {
    let errors = errors.to_lowercase();
    LOGIN.iter().any(|sign| errors.contains(sign))
}

pub(super) fn restore(
    root: &Path,
    config: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<Restored> {
    let repo = Repo::own(root)?;
    let _stop = Watch::start();
    let _lock = Lock::take(&repo)?;
    put_back(&repo.common)?;
    let Some(note) = Note::read(&repo.common)? else {
        return Err(io::Error::other(
            "QtClean не обрезал историю этого хранилища: его записки qtclean-history.json нет.",
        ));
    };
    // A terminal or an editor at work in the project is the usual state when the history is
    // wanted back, and a restore only adds: what Git itself has unfinished holds it.
    if let Some(block) = held(&repo, Depth::Quick) {
        return Err(io::Error::other(block.sentence()));
    }
    if cut(&repo, &note)? {
        match note.way {
            Way::Remote => from_server(&repo, &note, progress)?,
            Way::Bundle => from_archive(&repo, &note, config, progress)?,
        }
    } else {
        // The boundary is gone already: a restore stopped after its check, or somebody ran
        // `git fetch --unshallow`. The store must be whole without it.
        repo.step(&FSCK, None, LONG).map_err(|why| {
            io::Error::other(format!(
                "Границы истории в хранилище уже нет, но история неполна: {why}"
            ))
        })?;
        forget(&repo)?;
    }
    Note::remove(&repo.common)?;
    Ok(Restored {
        commits: repo.commits()?,
    })
}

/// The boundary that the note drew is still in `shallow`, at least in part.
fn cut(repo: &Repo, note: &Note) -> io::Result<bool> {
    let lines = boundary(&repo.common)?;
    Ok(lines.iter().any(|line| note.tips.contains(line)))
}

fn from_server(repo: &Repo, note: &Note, progress: &mut (dyn Write + Send)) -> io::Result<()> {
    // The remote by its name, or, when that name is gone, by the address the note kept.
    let named = note
        .remote
        .as_deref()
        .filter(|name| repo.url(name).is_some());
    let fetch = ["fetch", "--quiet", "--unshallow", UPLOAD_PACK];
    let (source, fetch) = match (named, note.url.as_deref()) {
        (Some(name), _) => (name, [&fetch[..], &[name]].concat()),
        (None, Some(url)) => {
            let into = "+refs/heads/*:refs/qtclean-history/fetched/*";
            (url, [&fetch[..], &[url, into]].concat())
        }
        (None, None) => {
            return Err(io::Error::other(
                "Удалённого репозитория из записки об обрезке больше нет, и адреса его записка \
                 не хранит.",
            ));
        }
    };
    say(progress, "fetch");
    let said = attempt(&repo.root, &fetch, None, FETCH)?;
    forget(repo)?;
    if !said.done {
        if login(&said.errors) {
            return Err(io::Error::other(
                "Git просит вход. Выполните в папке проекта: git fetch --unshallow",
            ));
        }
        return Err(io::Error::other(format!(
            "Git не получил историю с сервера {source}: {}",
            said.why()
        )));
    }
    if cut(repo, note)? {
        return Err(io::Error::other(format!(
            "Сервер {source} вернул историю не полностью: часть коммитов осталась обрезанной."
        )));
    }
    say(progress, "check");
    repo.step(&FSCK, None, LONG).map(drop)
}

fn from_archive(
    repo: &Repo,
    note: &Note,
    config: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<()> {
    let Some(snapshot) = note.snapshots.first() else {
        return Err(io::Error::other(
            "В записке об обрезке нет снимка архива с историей.",
        ));
    };
    let archive = vault::readiness(config);
    if !archive.reachable {
        let problem = archive.problem.unwrap_or_default();
        return Err(io::Error::other(format!("Архив недоступен. {problem}")));
    }
    if note.archive_id.is_some() && archive.id != note.archive_id {
        let place = note.archive.as_deref().unwrap_or_default();
        return Err(io::Error::other(format!(
            "История лежит в другом архиве: {place}. Подключите его в настройках архива и \
             повторите."
        )));
    }
    let folder = fresh(&repo.common.join(FOLDER))?;
    let back = unfold(repo, note, config, snapshot, &folder, progress);
    let tidy = forget(repo);
    let _ = fs::remove_dir_all(&folder);
    back.and(tidy)
}

/// The bundle from the archive goes into the store, its refs under `SCRATCH`, and the store is
/// checked without the note's boundary.
fn unfold(
    repo: &Repo,
    note: &Note,
    config: &Path,
    snapshot: &str,
    folder: &Path,
    progress: &mut (dyn Write + Send),
) -> io::Result<()> {
    vault::restore(config, snapshot, Destination::Folder(folder), progress)?;
    let file = folder.join(BUNDLE);
    let file = file
        .to_str()
        .ok_or_else(|| io::Error::other("Путь к хранилищу Git записан не в UTF-8."))?;
    say(progress, "bundle");
    repo.step(&["bundle", "verify", "--quiet", file], None, LONG)?;
    // `git fetch` from the bundle would find every tip already here and take nothing:
    // `unbundle` stores all of its objects.
    let listed = repo.step(&["bundle", "unbundle", file], None, LONG)?;
    forget(repo)?;
    let updates: String = listed
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once(' ')?;
            let name = name.strip_prefix("refs/").unwrap_or(name);
            Some(format!("update {SCRATCH}{name} {id}\n"))
        })
        .collect();
    repo.step(&["update-ref", "--stdin"], Some(updates.as_bytes()), LONG)?;
    say(progress, "check");
    without(repo, note, || repo.step(&FSCK, None, LONG).map(drop))
}

/// Checks the store without the note's boundary. The whole `shallow` waits in `ASIDE`
/// meanwhile, and a boundary that a later shallow fetch drew stays in place. A store that is
/// not whole gets its boundary back, and a stopped check leaves `ASIDE` for the next look or
/// restore to put back.
fn without(repo: &Repo, note: &Note, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let (shallow, aside) = (repo.common.join("shallow"), repo.common.join(ASIDE));
    let others: Vec<String> = boundary(&repo.common)?
        .into_iter()
        .filter(|line| !note.tips.contains(line))
        .collect();
    fs::rename(&shallow, &aside)?;
    let checked = match others.is_empty() {
        true => Ok(()),
        false => draw(&repo.common, &others),
    }
    .and_then(|()| check());
    let Err(why) = checked else {
        return fs::remove_file(&aside);
    };
    match fs::rename(&aside, &shallow) {
        Ok(()) => Err(io::Error::other(format!(
            "История из архива неполна: {why}. Хранилище осталось обрезанным, как было."
        ))),
        Err(back) => Err(io::Error::other(format!(
            "История из архива неполна: {why}. Вернуть границу истории на место не удалось: \
             {back}. Она лежит в .git/{ASIDE}, и QtClean вернёт её при следующем просмотре \
             хранилища."
        ))),
    }
}

/// Removes the scratch refs, also those an interrupted run left.
fn forget(repo: &Repo) -> io::Result<()> {
    let listed = repo.ask(&["for-each-ref", "--format=delete %(refname)", SCRATCH])?;
    if listed.trim().is_empty() {
        return Ok(());
    }
    repo.step(&["update-ref", "--stdin"], Some(listed.as_bytes()), LONG)
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both failures are told: why the history did not come back, and why the boundary could
    /// not be put back; the next look puts it back.
    #[cfg(unix)]
    #[test]
    fn a_boundary_that_cannot_be_put_back_is_told_with_the_reason_it_was_taken_out() {
        use std::os::unix::fs::PermissionsExt;
        // Root writes into a folder without write permission.
        if unsafe { libc::getuid() } == 0 {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let common = folder.path().to_path_buf();
        let repo = Repo {
            root: common.clone(),
            common: common.clone(),
        };
        fs::write(common.join("shallow"), "ours\nforeign\n").unwrap();
        let note = Note {
            time: 0,
            way: Way::Bundle,
            remote: None,
            url: None,
            archive: None,
            archive_id: None,
            snapshots: Vec::new(),
            commits: 9,
            tips: vec!["ours".into()],
        };
        let mode = |mode| fs::set_permissions(&common, fs::Permissions::from_mode(mode)).unwrap();
        let failed = without(&repo, &note, || {
            mode(0o555);
            Err(io::Error::other("git fsck: missing commit"))
        });
        mode(0o755);
        let failed = failed.unwrap_err().to_string();
        let told = failed.contains("git fsck: missing commit")
            && failed.contains("Вернуть границу истории на место не удалось");
        assert!(told, "{failed}");
        assert_eq!(
            fs::read_to_string(common.join("shallow")).unwrap(),
            "foreign\n"
        );
        put_back(&common).unwrap();
        let whole = fs::read_to_string(common.join("shallow")).unwrap();
        assert_eq!(whole, "ours\nforeign\n");
        assert!(!common.join(ASIDE).exists());
    }

    #[test]
    fn a_login_is_told_apart_from_other_failures() {
        for asked in [
            "fatal: could not read Username for 'https://example.invalid': terminal prompts disabled",
            "git@example.invalid: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            "remote: HTTP Basic: Access denied\nfatal: Authentication failed for 'https://example.invalid/x.git/'",
            "Host key verification failed.\nfatal: Could not read from remote repository.",
        ] {
            assert!(login(asked), "{asked}");
        }
        for other in [
            "fatal: '/nowhere' does not appear to be a git repository",
            "error: unable to create temporary file: Permission denied",
            "fatal: unable to access 'https://example.invalid/': Could not resolve host",
        ] {
            assert!(!login(other), "{other}");
        }
    }
}
