//! Read-only looks at the project that would otherwise cost the agent shell commands and the
//! owner tokens: the state of its Git repository and a search by name, size and age.
use crate::{
    agent::{field, invalid, plain},
    disk,
    host::git as run,
    model::now,
};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

/// A search stops after this many entries and says so.
const WALKED: usize = 300_000;
const SHOWN: usize = 40;

/// What decides whether a project can go: unsaved changes, commits that exist only on this
/// Mac, stashes and other working copies. What Git did not answer (a timeout on a large
/// tree, a refused directory) is `null`: an unknown state must never read as a clean one.
pub(super) fn git(root: &Path) -> Value {
    let inside = root
        .ancestors()
        .any(|above| fs::symlink_metadata(above.join(".git")).is_ok());
    if !inside {
        return json!({"repository": false});
    }
    let text = |args: &[&str]| {
        run(root, args)
            .and_then(|reply| reply.output())
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let lines = |args: &[&str]| text(args).map(|listed| listed.lines().count());
    let top = text(&["rev-parse", "--show-toplevel"]).map(|top| plain(top.trim(), 400));
    let status = text(&[
        "status",
        "--porcelain=v1",
        "--branch",
        "--untracked-files=normal",
    ]);
    let rows = status.as_deref().map(|status| {
        let mut rows = status.lines();
        let branch = rows.next().unwrap_or_default().trim_start_matches("## ");
        let untracked = rows.clone().filter(|row| row.starts_with("??")).count();
        (plain(branch, 160), rows.count() - untracked, untracked)
    });
    let last = text(&["log", "-1", "--format=%ct"]).and_then(|at| at.trim().parse::<u64>().ok());
    json!({
        "repository": top.as_ref().map(|_| true),
        // Set when the project is a folder inside a larger repository.
        "repository_root": top.filter(|top| Path::new(top) != root),
        "branch": rows.as_ref().map(|r| &r.0),
        "changed": rows.as_ref().map(|r| r.1),
        "untracked": rows.as_ref().map(|r| r.2),
        "local_only_commits": lines(&["rev-list", "--max-count=1000", "HEAD", "--branches", "--tags", "--not", "--remotes"]),
        "stashes": lines(&["stash", "list", "--format=%H"]),
        "worktrees": lines(&["worktree", "list"]),
        "remotes": text(&["remote"]).map(|names| names.lines().map(|n| plain(n, 80)).collect::<Vec<_>>()),
        "last_commit_days_ago": last.map(|at| now().saturating_sub(at) / 86_400),
    })
}

/// The same facts as one line of the project brief.
pub(super) fn git_line(root: &Path) -> String {
    let state = git(root);
    if state["repository"] == false {
        return "Git: not a repository.".into();
    }
    if state["repository"].is_null() || state["changed"].is_null() {
        return "Git: state unknown, git did not answer. Call the git tool again before anything that depends on it.".into();
    }
    let n = |key: &str| {
        state[key]
            .as_u64()
            .map_or("unknown".into(), |n| n.to_string())
    };
    let above = match state["repository_root"].as_str() {
        Some(top) => format!(" (a folder of the repository at {top})"),
        None => String::new(),
    };
    format!(
        "Git: {}{above} · {} changed, {} untracked · {} commits only on this Mac · {} stashes · {} worktrees.",
        field(&state, "branch"),
        n("changed"),
        n("untracked"),
        n("local_only_commits"),
        n("stashes"),
        n("worktrees"),
    )
}

#[cfg(unix)]
fn allocated(meta: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(meta) * 512
}
#[cfg(not(unix))]
fn allocated(meta: &fs::Metadata) -> u64 {
    meta.len()
}

/// Files or folders inside the project by a part of the name, a least size and a least age,
/// largest first. Git internals are not searched.
pub(super) fn find(root: &Path, base: &Path, args: &Value) -> io::Result<Value> {
    let name = field(args, "name").to_lowercase();
    let least = (args["min_mb"].as_f64().unwrap_or(0.0).max(0.0) * 1e6) as u64;
    let before = args["older_days"]
        .as_u64()
        .map(|days| now().saturating_sub(days * 86_400));
    let folders = match field(args, "kind") {
        "" | "file" => false,
        "dir" => true,
        _ => return Err(invalid("kind: file или dir")),
    };
    if folders && name.is_empty() {
        return Err(invalid("Для поиска папок укажите часть имени в name"));
    }
    let matches = |entry: &walkdir::DirEntry| {
        name.is_empty()
            || entry
                .file_name()
                .to_string_lossy()
                .to_lowercase()
                .contains(&name)
    };
    let old_enough = |path: &Path| match before {
        Some(limit) => crate::timeline::changed(path).is_some_and(|at| at <= limit),
        None => true,
    };
    let mut hits: Vec<(u64, std::path::PathBuf, bool)> = Vec::new();
    let mut walked = 0;
    // Every match counts, also the ones that fall off the list of the largest.
    let mut matched = 0;
    let mut limited = false;
    let mut walk = walkdir::WalkDir::new(base)
        .min_depth(1)
        .same_file_system(true)
        .into_iter();
    while let Some(entry) = walk.next() {
        let Ok(entry) = entry else { continue };
        walked += 1;
        if walked > WALKED {
            limited = true;
            break;
        }
        let kind = entry.file_type();
        if kind.is_dir() {
            if entry.file_name() == ".git" {
                walk.skip_current_dir();
            } else if folders && matches(&entry) && old_enough(entry.path()) {
                // A matching folder is one hit. Its inside is measured below, not searched.
                // Measuring is the costly part, so only so many folders are measured.
                if hits.len() < SHOWN * 5 {
                    hits.push((0, entry.into_path(), true));
                } else {
                    limited = true;
                }
                walk.skip_current_dir();
            }
        } else if !folders
            && kind.is_file()
            && matches(&entry)
            && let Ok(meta) = fs::symlink_metadata(entry.path())
            && allocated(&meta) >= least
            && old_enough(entry.path())
        {
            matched += 1;
            hits.push((allocated(&meta), entry.into_path(), false));
            // Only the largest are shown. The list must not grow with the tree.
            if hits.len() > SHOWN * 50 {
                hits.sort_by_key(|hit| std::cmp::Reverse(hit.0));
                hits.truncate(SHOWN);
            }
        }
    }
    if folders {
        let members: Vec<&Path> = hits.iter().map(|hit| hit.1.as_path()).collect();
        let measured = disk::measure_group(base, &members);
        let sized: Vec<_> = measured
            .into_iter()
            .map(|(path, (bytes, _))| (bytes, path.to_path_buf(), true))
            .filter(|hit| hit.0 >= least)
            .collect();
        hits = sized;
        matched = hits.len();
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let shown: Vec<_> = hits
        .iter()
        .take(SHOWN)
        .map(|(bytes, path, folder)| {
            json!({
                "path": path.strip_prefix(root).unwrap_or(path),
                "kind": if *folder { "dir" } else { "file" },
                "bytes": bytes,
                "modified_days_ago": crate::timeline::changed(path)
                    .map(|at| now().saturating_sub(at) / 86_400),
            })
        })
        .collect();
    Ok(json!({"matches": shown, "more": matched - shown.len(), "limited": limited}))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn find_ranks_files_and_whole_folders_and_stays_out_of_git() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        for dir in [
            "apps/web/.next/cache",
            "node_modules/pad",
            ".git/objects",
            "logs",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("apps/web/.next/cache/0.pack"), vec![1; 300_000]).unwrap();
        fs::write(root.join("node_modules/pad/index.js"), vec![1; 9000]).unwrap();
        fs::write(root.join(".git/objects/pack.pack"), vec![1; 900_000]).unwrap();
        fs::write(root.join("logs/build.LOG"), vec![1; 120_000]).unwrap();
        fs::write(root.join("logs/tiny.log"), b"x").unwrap();

        let all = find(&root, &root, &json!({})).unwrap();
        let paths = |found: &Value| -> Vec<String> {
            found["matches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["path"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(
            paths(&all),
            [
                "apps/web/.next/cache/0.pack",
                "logs/build.LOG",
                "node_modules/pad/index.js",
                "logs/tiny.log"
            ]
        );
        let logs = find(&root, &root, &json!({"name": ".log", "min_mb": 0.05})).unwrap();
        assert_eq!(paths(&logs), ["logs/build.LOG"]);
        assert!(paths(&find(&root, &root, &json!({"older_days": 2})).unwrap()).is_empty());
        let folders = find(&root, &root, &json!({"name": "NEXT", "kind": "dir"})).unwrap();
        assert_eq!(paths(&folders), ["apps/web/.next"]);
        assert!(folders["matches"][0]["bytes"].as_u64().unwrap() >= 300_000);
        assert!(find(&root, &root, &json!({"kind": "dir"})).is_err());
        let inside = find(&root, &root.join("logs"), &json!({})).unwrap();
        assert_eq!(paths(&inside), ["logs/build.LOG", "logs/tiny.log"]);
    }

    #[test]
    fn git_reports_what_would_be_lost_with_the_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        assert_eq!(git(&root), json!({"repository": false}));
        let run = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}: {done:?}");
        };
        run(&["init", "-q", "-b", "main"]);
        fs::write(root.join("a.txt"), b"1").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-q", "-m", "one"]);
        fs::write(root.join("a.txt"), b"2").unwrap();
        fs::write(root.join("new.txt"), b"3").unwrap();
        let state = git(&root);
        assert_eq!(
            (
                &state["branch"],
                &state["changed"],
                &state["untracked"],
                &state["local_only_commits"]
            ),
            (&json!("main"), &json!(1), &json!(1), &json!(1))
        );
        assert_eq!(
            (&state["stashes"], &state["worktrees"]),
            (&json!(0), &json!(1))
        );
        // Git refuses this repository now. Its state is unknown, which is not "clean".
        fs::write(root.join(".git/HEAD"), b"garbage").unwrap();
        let broken = git(&root);
        assert!(
            broken["repository"].is_null()
                && broken["changed"].is_null()
                && broken["stashes"].is_null(),
            "{broken}"
        );
        assert!(git_line(&root).starts_with("Git: state unknown"));
        fs::write(root.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
        let line = git_line(&root);
        assert!(
            line.starts_with(
                "Git: main · 1 changed, 1 untracked · 1 commits only on this Mac · 0 stashes"
            ),
            "{line}"
        );
    }
}
