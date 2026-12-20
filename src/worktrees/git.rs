//! The Git state of a checkout's folder, as information for the owner: a plan shows it, and an
//! export records it so that it can stand in for the project only as it was. Nothing here
//! refuses a removal: the snapshot keeps the repository with its uncommitted and unpushed work.
use crate::{disk, host::git as run, model::digest};
use serde::Serialize;
use std::{fs, path::Path};

/// What Git did not answer is `None`: an unknown state must never read as a clean one.
#[derive(Clone, Default, Serialize)]
pub(crate) struct Git {
    pub repository: bool,
    /// The larger repository the folder lies in, when it is not one of its own. That
    /// repository stays, so its commits and stashes are not counted here.
    pub enclosing: Option<String>,
    pub branch: Option<String>,
    /// Changed and untracked files inside the folder.
    pub changed: Option<usize>,
    pub untracked: Option<usize>,
    /// Commits that no remote has.
    pub local_only_commits: Option<usize>,
    pub stashes: Option<usize>,
    /// Digests of the refs and of the working tree listing, for the confirmation token.
    #[serde(skip)]
    pub refs: Option<String>,
    #[serde(skip)]
    pub tree: Option<String>,
}

/// A repository of its own, with a working tree or bare, rather than a folder of a larger one.
pub(crate) fn own(root: &Path) -> bool {
    let git = root.join(".git");
    let bare = ["objects", "refs"]
        .iter()
        .all(|dir| root.join(dir).is_dir());
    (disk::physical(&git) && git.is_dir()) || (bare && root.join("HEAD").is_file())
}

pub(crate) fn observe(root: &Path) -> Git {
    let inside = |above: &Path| fs::symlink_metadata(above.join(".git")).is_ok();
    if !root.ancestors().any(inside) {
        return Git::default();
    }
    let text = |args: &[&str]| {
        let answer = run(root, args).and_then(|reply| reply.output()).ok();
        answer.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let lines = |args: &[&str]| text(args).map(|listed| listed.lines().count());
    let top = text(&["rev-parse", "--show-toplevel"]).map(|top| top.trim().to_owned());
    let enclosing = top.filter(|top| Path::new(top) != root);
    let own = enclosing.is_none();
    // The listing covers the folder alone, also when the repository is larger.
    let status = text(&[
        "status",
        "--porcelain=v1",
        "--branch",
        "--untracked-files=normal",
        "--",
        ".",
    ]);
    let rows = status.as_deref().map(|status| {
        let mut rows = status.lines();
        let branch = rows.next().unwrap_or_default().trim_start_matches("## ");
        let untracked = rows.clone().filter(|row| row.starts_with("??")).count();
        (branch.to_owned(), rows.count() - untracked, untracked)
    });
    let unpushed = [
        "rev-list",
        "--max-count=1000",
        "HEAD",
        "--branches",
        "--tags",
        "--not",
        "--remotes",
    ];
    let refs = || text(&["show-ref", "--head"]).map(|refs| digest(refs.as_bytes()));
    Git {
        repository: true,
        branch: rows.as_ref().map(|rows| rows.0.clone()),
        changed: rows.as_ref().map(|rows| rows.1),
        untracked: rows.as_ref().map(|rows| rows.2),
        local_only_commits: own.then(|| lines(&unpushed)).flatten(),
        stashes: own
            .then(|| lines(&["stash", "list", "--format=%H"]))
            .flatten(),
        // The stash is a ref too.
        refs: own.then(refs).flatten(),
        tree: status.map(|status| digest(status.as_bytes())),
        enclosing,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn unsaved_work_is_counted_and_an_unknown_state_is_not_a_clean_one() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let none = observe(&root);
        assert!(!none.repository && none.changed.is_none() && none.refs.is_none());
        let git = |args: &[&str]| {
            let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
            assert!(run(&root, &[&author[..], args].concat()).unwrap().success());
        };
        git(&["init", "-q", "-b", "main"]);
        fs::write(root.join("a.txt"), "1").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "one"]);
        let clean = observe(&root);
        let counts = |git: &Git| {
            (
                git.changed,
                git.untracked,
                git.local_only_commits,
                git.stashes,
            )
        };
        assert_eq!(counts(&clean), (Some(0), Some(0), Some(1), Some(0)));
        assert_eq!(clean.branch.as_deref(), Some("main"));
        assert!(clean.repository && clean.enclosing.is_none());

        fs::write(root.join("a.txt"), "2").unwrap();
        fs::write(root.join("new.txt"), "3").unwrap();
        let dirty = observe(&root);
        assert_eq!(counts(&dirty), (Some(1), Some(1), Some(1), Some(0)));
        assert_eq!(dirty.refs, clean.refs);
        assert_ne!(dirty.tree, clean.tree);
        git(&["commit", "-q", "-am", "two"]);
        assert_ne!(observe(&root).refs, clean.refs);

        // A folder of the repository is not a repository of its own: only what lies in it
        // is counted, and the history that stays with the repository is not.
        fs::create_dir(root.join("part")).unwrap();
        fs::write(root.join("part/draft.txt"), "4").unwrap();
        let part = observe(&root.join("part"));
        assert_eq!(part.enclosing.as_deref(), root.to_str());
        assert_eq!(counts(&part), (Some(0), Some(1), None, None));
        assert!(part.refs.is_none() && part.tree.is_some());
        assert_eq!(observe(&root).untracked, Some(2));

        fs::write(root.join(".git/HEAD"), "garbage").unwrap();
        let broken = observe(&root);
        assert!(broken.repository && broken.changed.is_none() && broken.stashes.is_none());
    }
}
