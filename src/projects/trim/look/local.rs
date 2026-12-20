//! The `local` group: what Git ignores in the project folder may be cut, new work it does not
//! track stays. Without Git, every entry of the folder that no rule recognized is a row. Settings
//! and keys are the only copy of what they hold: they stay, they are never rows, and a folder
//! that holds one is locked for its sake.
use super::{
    rows::{How, Row, Search, Section},
    shown,
};
use crate::{host::git, projects::sheet::Place, scope::Snapshot};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

/// Names of settings and keys, compared without regard to case: whole names, beginnings and
/// endings. This is the one list the trim knows them by.
const NAMES: [&str; 7] = [
    ".env",
    ".envrc",
    ".dev.vars",
    ".npmrc",
    ".netrc",
    ".git-credentials",
    ".pgpass",
];
const STARTS: [&str; 9] = [
    ".env.",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "credentials",
    ".credentials",
    "secrets",
    ".secrets",
];
const ENDS: [&str; 9] = [
    ".pem",
    ".key",
    ".p12",
    ".p8",
    ".pfx",
    ".jks",
    ".keystore",
    ".tfstate",
    ".tfvars",
];
/// Why an entry of a root without Git is locked, and everything below it.
pub(super) const SOLE: &str = "В проекте нет Git: здесь могут быть единственные исходники.";
/// The search inside a folder reads at most this many entries, however deep they lie. A folder
/// with more than that counts as too large to tell.
pub(in crate::projects::trim) const BUDGET: usize = 5_000;

/// A setting or a key, by its own name.
pub(super) fn setting(path: &Path) -> bool {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
    else {
        return false;
    };
    NAMES.contains(&name.as_str())
        || STARTS.iter().any(|start| name.starts_with(start))
        || ENDS.iter().any(|end| name.ends_with(end))
}

/// Settings, keys and repositories inside a folder, in the order of their names. What an
/// install fills (`node_modules`), Git's own data, the folders in `skipped` and a setting that
/// is a folder are not entered.
pub(super) fn search(folder: &Path, budget: usize, skipped: &[PathBuf]) -> Search {
    let mut found = Search::default();
    let skipped: HashSet<&Path> = skipped.iter().map(PathBuf::as_path).collect();
    let mut walk = WalkDir::new(folder)
        .min_depth(1)
        .same_file_system(true)
        .sort_by_file_name()
        .into_iter();
    let mut seen = 0;
    while let Some(item) = walk.next() {
        seen += 1;
        if seen > budget {
            found.cut_short = true;
            break;
        }
        let Ok(entry) = item else { continue };
        let name = entry.file_name();
        let enter = if skipped.contains(entry.path()) {
            false
        } else if name == ".git" {
            found
                .repositories
                .extend(entry.path().parent().map(Path::to_path_buf));
            false
        } else if setting(entry.path()) {
            found.settings.push(entry.path().to_path_buf());
            false
        } else {
            name != "node_modules"
        };
        if entry.file_type().is_dir() && !enter {
            walk.skip_current_dir();
        }
    }
    found
}

/// Entries of the folder that Git does not track, in Git's order. An ignored folder is one
/// entry, as Git collapses it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Listing {
    pub ignored: Vec<PathBuf>,
    pub untracked: Vec<PathBuf>,
}

/// Git's listing of the folder, asked once. `None` when Git did not answer: an unknown
/// listing must never read as an empty one.
pub(super) fn listing(root: &Path) -> Option<Listing> {
    let ask = |args: &[&str]| git(root, args).and_then(|reply| reply.output()).ok();
    // Git names entries from the top of the repository, which may lie above the folder.
    let prefix = ask(&["rev-parse", "--show-prefix"])?;
    let status = ask(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--ignored=matching",
        "--untracked-files=normal",
        "--",
        ".",
    ])?;
    Some(parse(
        &status,
        root,
        prefix.strip_suffix(b"\n").unwrap_or(&prefix),
    ))
}

/// A name as Git gave it. A name that is not UTF-8 keeps its bytes, so it is still shown.
#[cfg(unix)]
fn named(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(bytes).into()
}
#[cfg(not(unix))]
fn named(bytes: &[u8]) -> PathBuf {
    String::from_utf8_lossy(bytes).into_owned().into()
}

pub(super) fn parse(status: &[u8], root: &Path, prefix: &[u8]) -> Listing {
    let mut listing = Listing::default();
    let mut fields = status.split(|b| *b == 0);
    while let Some(field) = fields.next() {
        let (Some(code), Some(name)) = (field.get(..3), field.get(3..)) else {
            continue;
        };
        // A rename or a copy names its source in the next field.
        if code[..2].iter().any(|c| matches!(c, b'R' | b'C')) {
            fields.next();
        }
        let Some(name) = name.strip_prefix(prefix) else {
            continue;
        };
        let path = root.join(named(name.strip_suffix(b"/").unwrap_or(name)));
        match code {
            b"!! " => listing.ignored.push(path),
            b"?? " => listing.untracked.push(path),
            _ => {}
        }
    }
    listing
}

/// The rows of the `local` group and what stays beside them.
pub(super) struct Entries {
    pub rows: Vec<Row>,
    /// New work Git does not track, as the owner reads it.
    pub untracked: Option<Vec<String>>,
    pub settings: Option<Vec<String>>,
}
/// What Git ignores in the folder, `listing` being Git's answer, or, without Git, every entry
/// that no rule recognized. Settings and keys are listed apart and never become rows. `None`
/// when Git did not answer or the folder could not be read.
pub(super) fn entries(
    snapshot: &Snapshot,
    root: &Path,
    home: &Path,
    repository: bool,
    listing: Option<Listing>,
) -> Option<Entries> {
    let (entries, untracked) = if repository {
        let listing = listing?;
        (listing.ignored, Some(listing.untracked))
    } else {
        let entries = fs::read_dir(root).ok()?;
        let entries = entries.filter_map(|entry| Some(entry.ok()?.path()));
        (entries.collect(), None)
    };
    let known = |path: &PathBuf| !snapshot.catalogued(path);
    let shown = |path: &Path| shown(root, home, path);
    let untracked = untracked.map(|new| new.into_iter().filter(known).collect::<Vec<_>>());
    let (settings, entries): (Vec<PathBuf>, Vec<PathBuf>) = entries
        .into_iter()
        .filter(known)
        .partition(|path| setting(path));
    // Without Git, what no rule recognized may be the only copy of the source.
    let lock = (!repository).then(|| SOLE.to_owned());
    let rows = entries.into_iter().map(|path| {
        let how = How::Owner { lock: lock.clone() };
        Row::new(
            Section::Local,
            shown(&path),
            "entry",
            Place::Path(path),
            how,
        )
    });
    Some(Entries {
        rows: rows.collect(),
        untracked: untracked.map(|new| new.iter().map(|path| shown(path)).collect()),
        settings: Some(settings.iter().map(|path| shown(path)).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_entries_are_read_from_the_top_of_the_repository_and_renames_skip_their_source() {
        let status = b"?? app/notes.md\0R  app/new.rs\0?? app/old.rs\0!! app/node_modules/\0\
            !! other/out/\0 M app/main.rs\0";
        let listing = parse(status, Path::new("/w/repo/app"), b"app/");
        let expected = Listing {
            ignored: vec!["/w/repo/app/node_modules".into()],
            untracked: vec!["/w/repo/app/notes.md".into()],
        };
        assert_eq!(listing, expected);
    }

    #[test]
    #[cfg(unix)]
    fn a_name_that_is_not_utf8_is_listed_and_shown_lossily() {
        let listing = parse(b"!! out\xff/\0?? new\xfe.md\0", Path::new("/w/repo"), b"");
        assert_eq!(listing.ignored, [named(b"/w/repo/out\xff")]);
        assert_eq!(
            listing.untracked[0].display().to_string(),
            "/w/repo/new\u{fffd}.md"
        );
    }

    #[test]
    fn settings_and_keys_are_known_by_their_own_name() {
        let kept = [
            ".env",
            ".ENV.local",
            ".envrc",
            ".dev.vars",
            "server.pem",
            "config/local.key",
            "AuthKey.p8",
            "cert.pfx",
            "release.jks",
            "id_ed25519.pub",
            "id_ecdsa",
            "id_dsa.pub",
            "credentials.json",
            ".credentials.yml",
            "secrets",
            ".secrets.toml",
            ".npmrc",
            ".git-credentials",
            ".pgpass",
            "release.keystore",
            "terraform.tfstate",
            "prod.tfvars",
        ];
        for name in kept {
            assert!(setting(Path::new(name)), "{name}");
        }
        for name in [
            "environment",
            "keys",
            "output",
            "notes.md",
            "env",
            "keychain.md",
        ] {
            assert!(!setting(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_search_finds_settings_and_repositories_at_any_depth_and_says_when_it_stopped() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("data");
        let files = [
            "a/.env",
            "a/b/c/.env",
            "pkg/node_modules/x/.env",
            "lib/.git/HEAD",
            "out/key.pem",
        ];
        for path in files {
            fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
            fs::write(folder.join(path), "").unwrap();
        }
        let skipped = [folder.join("out")];
        let found = search(&folder, BUDGET, &skipped);
        let settings = ["a/.env", "a/b/c/.env"].map(|path| folder.join(path));
        assert_eq!(found.settings, settings);
        assert_eq!(found.repositories, [folder.join("lib")]);
        assert!(!found.cut_short);
        // More entries than the budget.
        assert!(search(&folder, 5, &skipped).cut_short);
    }
}
