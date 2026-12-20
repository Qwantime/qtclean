//! Stores that share objects. A server that is this very store, one of its checkouts, or a
//! repository that takes its objects from this store holds nothing of its own; a project that
//! takes objects from this store breaks when they go.

use super::git::Repo;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// `objects/info/alternates` may name a store that names another; Git follows five.
const CHAIN: usize = 5;

/// The folder a remote's address names, when the address is a folder on this computer: a
/// path, or `file://`. Git reads `host:path` with no slash before the colon as ssh.
fn local(url: &str, base: &Path) -> Option<PathBuf> {
    if let Some(path) = url.strip_prefix("file://") {
        return Some(PathBuf::from(path));
    }
    if url.contains("://") {
        return None;
    }
    let (colon, slash) = (url.find(':'), url.find('/'));
    if colon.is_some_and(|colon| slash.is_none_or(|slash| colon < slash)) {
        return None;
    }
    Some(base.join(url))
}

/// The Git directory that the repository at `root` keeps its objects in: its own, or that of
/// the store its checkout belongs to. Read from the files, without Git.
fn store_of(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    if dot.is_file() {
        let pointer = fs::read_to_string(&dot).ok()?;
        let admin = root.join(pointer.trim().strip_prefix("gitdir:")?.trim());
        return Some(match fs::read_to_string(admin.join("commondir")) {
            Ok(common) => admin.join(common.trim()),
            Err(_) => admin,
        });
    }
    let bare = root.join("HEAD").is_file() && root.join("objects").is_dir();
    bare.then(|| root.to_path_buf())
}

/// Whether `objects` takes objects from `from`, directly or through other stores.
fn borrows(objects: &Path, from: &Path, chain: usize) -> bool {
    let Ok(listed) = fs::read_to_string(objects.join("info/alternates")) else {
        return false;
    };
    let named = listed.lines().map(str::trim);
    let named = named.filter(|line| !line.is_empty() && !line.starts_with('#'));
    named
        .filter_map(|line| objects.join(line.trim_matches('"')).canonicalize().ok())
        .any(|lent| lent == from || (chain > 0 && borrows(&lent, from, chain - 1)))
}

fn own_objects(repo: &Repo) -> Option<PathBuf> {
    repo.common.join("objects").canonicalize().ok()
}

/// A remote at this address keeps a history of its own: it is on another computer, or it is
/// a repository here that is not this store, takes no objects from it and is not shallow
/// itself, as a `git clone --depth 1` kept as a backup is.
pub(super) fn elsewhere(repo: &Repo, url: &str) -> bool {
    let Some(place) = local(url, &repo.root) else {
        return true;
    };
    // Nothing there: the server check fails on its own.
    let (Ok(place), Some(ours)) = (place.canonicalize(), own_objects(repo)) else {
        return true;
    };
    let Some(theirs) = store_of(&place) else {
        return !place.starts_with(&repo.common);
    };
    let Ok(objects) = theirs.join("objects").canonicalize() else {
        return true;
    };
    objects != ours && !borrows(&objects, &ours, CHAIN) && !theirs.join("shallow").exists()
}

/// This store takes objects from another.
pub(super) fn borrowing(repo: &Repo) -> bool {
    repo.common.join("objects/info/alternates").exists()
}

/// The first of these projects whose store takes objects from this one. A project that takes
/// objects from nowhere costs one read of a file that is not there.
pub(super) fn borrower<'a>(repo: &Repo, others: &'a [PathBuf]) -> Option<&'a Path> {
    let ours = own_objects(repo)?;
    let lends = |other: &Path| {
        let objects = store_of(other)?.join("objects");
        fs::metadata(objects.join("info/alternates")).ok()?;
        let objects = objects.canonicalize().ok()?;
        Some(objects != ours && borrows(&objects, &ours, CHAIN))
    };
    let mut others = others.iter().map(PathBuf::as_path);
    others.find(|other| lends(other) == Some(true))
}

#[cfg(test)]
mod tests {
    use super::local;
    use std::path::{Path, PathBuf};

    #[test]
    fn an_address_on_this_computer_is_told_from_one_on_another() {
        let base = Path::new("/Work/shop");
        let here = |url: &str| local(url, base);
        assert_eq!(
            here("/srv/git/shop.git"),
            Some(PathBuf::from("/srv/git/shop.git"))
        );
        assert_eq!(
            here("file:///srv/shop.git"),
            Some(PathBuf::from("/srv/shop.git"))
        );
        assert_eq!(
            here("../shop-server"),
            Some(PathBuf::from("/Work/shop/../shop-server"))
        );
        assert_eq!(
            here("./odd:name"),
            Some(PathBuf::from("/Work/shop/./odd:name"))
        );
        for there in [
            "git@example.invalid:team/shop.git",
            "example.invalid:shop.git",
            "ssh://git@example.invalid/shop.git",
            "https://example.invalid/shop.git",
        ] {
            assert_eq!(here(there), None, "{there}");
        }
    }
}
