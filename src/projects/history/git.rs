//! Git as the history operations run it. A quick question goes through `host::git`, like
//! every other question the engine asks; a step that rewrites or checks the store gets a budget
//! of its own and keeps what Git said.
//!
//! Nothing can ask anybody anything: there is no terminal (`GIT_TERMINAL_PROMPT=0`, stdin
//! empty), no credential helper, no askpass program, and ssh runs with `BatchMode=yes`; it may
//! use the owner's ssh agent, which asks nobody.
//!
//! No setting of the repository can make a step run a program: hooks point to `/dev/null`, the
//! file system monitor is off, transports are only file, git, ssh, http and https (no `ext::`,
//! no remote helper, also not through `remote.<name>.vcs`), the remote being asked uses
//! Git's own `git-upload-pack`, and a store whose `gc.recentObjectsHook` names a program is
//! held. No step checks out or hashes working files, so no filter runs either. What this does
//! not cover is the owner's global and system configuration, which Git reads as always.

use crate::{
    host,
    projects::vault::process::{Feed, Sink, locate, run, tool},
};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// A step that packs or checks a large store takes minutes.
pub(super) const LONG: Duration = Duration::from_secs(30 * 60);
/// A server that has not answered in this time does not answer.
pub(super) const SERVER: Duration = Duration::from_secs(20);
/// Fetching a history back from the server.
pub(super) const FETCH: Duration = Duration::from_secs(10 * 60);

/// Whether every object that a ref, a HEAD or the index reaches is there, `shallow` heeded.
pub(super) const FSCK: [&str; 4] = [
    "fsck",
    "--connectivity-only",
    "--no-dangling",
    "--no-progress",
];

/// The options of `host::git`, and an empty list of credential helpers, no askpass program,
/// an ssh that fails instead of asking, and no transport that runs a program.
const QUIET: [&str; 26] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.untrackedCache=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "credential.helper=",
    "-c",
    "core.askPass=",
    "-c",
    "core.sshCommand=ssh -o BatchMode=yes",
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.file.allow=always",
    "-c",
    "protocol.git.allow=always",
    "-c",
    "protocol.ssh.allow=always",
    "-c",
    "protocol.http.allow=always",
    "-c",
    "protocol.https.allow=always",
    "-c",
    "protocol.ext.allow=never",
];

/// Makes the remote being asked use Git's own `git-upload-pack`, whatever the repository's
/// `remote.<name>.uploadpack` names. Given as `-c`, that setting would not win: Git takes
/// the repository's value as the first of two.
pub(super) const UPLOAD_PACK: &str = "--upload-pack=git-upload-pack";

/// A quick question with the same options.
fn quiet<'a>(args: &[&'a str]) -> Vec<&'a str> {
    [&QUIET[..], args].concat()
}

/// How a step ended, what it printed and what Git said on stderr.
pub(super) struct Said {
    pub done: bool,
    pub out: String,
    pub errors: String,
}
impl Said {
    /// The last words of Git, which say why it failed. `fsck` says it on stdout.
    pub fn why(&self) -> String {
        let told = match self.errors.trim() {
            "" => &self.out,
            _ => &self.errors,
        };
        let lines: Vec<&str> = told.lines().map(str::trim).collect();
        let said = lines.iter().rev().filter(|line| !line.is_empty()).take(3);
        let mut said: Vec<&str> = said.copied().collect();
        said.reverse();
        let said = said.join("; ");
        match said.char_indices().nth(400) {
            Some((end, _)) => format!("{}…", &said[..end]),
            None if said.is_empty() => "Git не объяснил причину".into(),
            None => said,
        }
    }
}

/// Runs one step in `cwd`. `input` is what Git reads on stdin.
pub(super) fn attempt(
    cwd: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    limit: Duration,
) -> io::Result<Said> {
    let mut command = tool(locate("git").unwrap_or_else(|| "git".into()));
    command
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(QUIET)
        .args(args);
    // The ssh agent holds the owner's keys; ssh asks it, never the owner.
    if let Some(agent) = std::env::var_os("SSH_AUTH_SOCK") {
        command.env("SSH_AUTH_SOCK", agent);
    }
    let mut out = Vec::new();
    let mut keep = |line: &[u8]| {
        out.extend_from_slice(line);
        out.push(b'\n');
    };
    let feed = input.map_or(Feed::Nothing, Feed::Text);
    let ended = run(command, feed, Sink::Lines(&mut keep), Some(limit))?;
    Ok(Said {
        done: ended.code == Some(0),
        out: String::from_utf8_lossy(&out).into_owned(),
        errors: ended.errors,
    })
}

/// One step that must succeed: its output, or an error with Git's own words.
pub(super) fn step(
    cwd: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    limit: Duration,
) -> io::Result<String> {
    let said = attempt(cwd, args, input, limit)?;
    if said.done {
        return Ok(said.out);
    }
    // The command, past the options and their values.
    let mut name = "";
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match *word {
            "-c" => drop(words.next()),
            word if word.starts_with('-') => {}
            word => {
                name = word;
                break;
            }
        }
    }
    Err(io::Error::other(format!("git {name}: {}", said.why())))
}

/// A checkout as `git worktree list` names it.
pub(super) struct Checkout {
    pub path: PathBuf,
    /// `None` for a branch without commits yet and for a bare repository.
    pub head: Option<String>,
    pub detached: bool,
    pub bare: bool,
    /// Git no longer finds its folder, as on a disk that is not connected.
    pub prunable: bool,
}

/// A repository of its own: the folder is its working tree or, when bare, the repository.
pub(super) struct Repo {
    pub root: PathBuf,
    /// The Git directory every checkout shares: objects, refs, `shallow`.
    pub common: PathBuf,
}
impl Repo {
    /// `None` when the folder is not a repository of its own: no repository, a folder inside a
    /// larger one, or a linked checkout. Git that does not answer is an error, not a `None`.
    pub fn open(root: &Path) -> io::Result<Option<Self>> {
        let bare_like = root.join("HEAD").is_file() && root.join("objects").is_dir();
        if !root.join(".git").exists() && !bare_like {
            return Ok(None);
        }
        let root = root.canonicalize()?;
        let args = [
            "rev-parse",
            "--is-bare-repository",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ];
        let asked = host::git(&root, &quiet(&args))?;
        if !asked.success() {
            return Ok(None);
        }
        let said = String::from_utf8_lossy(&asked.output()?).into_owned();
        let mut lines = said.lines();
        let (Some(bare), Some(dir), Some(common)) = (lines.next(), lines.next(), lines.next())
        else {
            return Err(io::Error::other("Git назвал не все папки хранилища."));
        };
        let (dir, common) = (
            Path::new(dir).canonicalize()?,
            Path::new(common).canonicalize()?,
        );
        let own = if bare == "true" {
            dir == root
        } else {
            let top = host::git(&root, &quiet(&["rev-parse", "--show-toplevel"]))?.output()?;
            let top = Path::new(String::from_utf8_lossy(&top).trim()).canonicalize()?;
            dir == common && top == root
        };
        Ok(own.then_some(Self { root, common }))
    }
    /// Opens the folder or says why it is not a store to work on.
    pub fn own(root: &Path) -> io::Result<Self> {
        Self::open(root)?.ok_or_else(|| {
            io::Error::other(format!(
                "{} не хранилище Git своего проекта.",
                root.display()
            ))
        })
    }
    /// A quick question, as the rest of the engine asks one.
    pub fn ask(&self, args: &[&str]) -> io::Result<String> {
        let answer = host::git(&self.root, &quiet(args))?.output()?;
        Ok(String::from_utf8_lossy(&answer).into_owned())
    }
    /// A question that Git answers with exit code 1 when there is nothing to tell.
    pub fn maybe(&self, args: &[&str]) -> io::Result<Option<String>> {
        let reply = host::git(&self.root, &quiet(args))?;
        match reply.code() {
            Some(1) => Ok(None),
            _ => Ok(Some(String::from_utf8_lossy(&reply.output()?).into_owned())),
        }
    }
    pub fn step(&self, args: &[&str], input: Option<&[u8]>, limit: Duration) -> io::Result<String> {
        step(&self.root, args, input, limit)
    }
    pub fn checkouts(&self) -> io::Result<Vec<Checkout>> {
        let listed = self.ask(&["worktree", "list", "--porcelain", "-z"])?;
        let records = listed.split("\0\0").filter(|record| !record.is_empty());
        let checkouts: Vec<Checkout> = records
            .map(|record| {
                let mut checkout = Checkout {
                    path: PathBuf::new(),
                    head: None,
                    detached: false,
                    bare: false,
                    prunable: false,
                };
                for field in record.split('\0') {
                    let (key, value) = field.split_once(' ').unwrap_or((field, ""));
                    match key {
                        "worktree" => checkout.path = value.into(),
                        "HEAD" if value.bytes().any(|b| b != b'0') => {
                            checkout.head = Some(value.to_owned())
                        }
                        "detached" => checkout.detached = true,
                        "bare" => checkout.bare = true,
                        "prunable" => checkout.prunable = true,
                        _ => {}
                    }
                }
                checkout
            })
            .collect();
        if checkouts.is_empty() || checkouts.iter().any(|c| !c.path.is_absolute()) {
            return Err(io::Error::other("Git вернул неполный список копий."));
        }
        Ok(checkouts)
    }
    /// Every commit a ref points to, tags peeled, and the HEAD of every checkout: sorted, each
    /// once. A ref to a tree or a blob has no history and is not a tip.
    pub fn tips(&self, checkouts: &[Checkout]) -> io::Result<Vec<String>> {
        let format = "--format=%(objectname) %(objecttype) %(*objectname) %(*objecttype)";
        let refs = self.ask(&["for-each-ref", format])?;
        let mut tips: BTreeSet<String> = refs
            .lines()
            .filter_map(|line| match line.split(' ').collect::<Vec<_>>()[..] {
                [id, "commit", ..] | [_, "tag", id, "commit"] => Some(id.to_owned()),
                _ => None,
            })
            .collect();
        tips.extend(checkouts.iter().filter_map(|c| c.head.clone()));
        let head = self.maybe(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
        tips.extend(head.map(|head| head.trim().to_owned()));
        Ok(tips.into_iter().collect())
    }
    /// Where a remote is, with `insteadOf` applied.
    pub fn url(&self, remote: &str) -> Option<String> {
        let url = self.maybe(&["remote", "get-url", remote]).ok().flatten()?;
        Some(url.trim().to_owned()).filter(|url| !url.is_empty())
    }
    /// The remote the current branch tracks, else the first remote.
    pub fn remote(&self) -> Option<String> {
        let branch = self.maybe(&["symbolic-ref", "--quiet", "--short", "HEAD"]);
        let tracked = branch.ok().flatten().and_then(|branch| {
            let key = format!("branch.{}.remote", branch.trim());
            self.maybe(&["config", "--get", &key]).ok().flatten()
        });
        let tracked = tracked.map(|name| name.trim().to_owned());
        let tracked = tracked.filter(|name| !name.is_empty() && name != ".");
        tracked.or_else(|| Some(self.ask(&["remote"]).ok()?.lines().next()?.to_owned()))
    }
    /// The entries of the stash. A stash ref without a reflog is still one.
    pub fn stashes(&self) -> io::Result<usize> {
        if self
            .maybe(&["rev-parse", "--verify", "--quiet", "refs/stash"])?
            .is_none()
        {
            return Ok(0);
        }
        let entries = self.ask(&["log", "--walk-reflogs", "--format=%H", "refs/stash", "--"])?;
        Ok(entries.lines().count().max(1))
    }
    /// The commits reachable from all refs and the checkouts' HEADs.
    pub fn commits(&self) -> io::Result<u64> {
        let counted = self.step(&["rev-list", "--count", "--all"], None, LONG)?;
        counted.trim().parse().map_err(io::Error::other)
    }
    /// The folders where Git marks an unfinished operation: the shared one, then one per linked
    /// checkout with the words that name that checkout.
    pub fn admins(&self) -> Vec<(PathBuf, String)> {
        let mut found = vec![(self.common.clone(), String::new())];
        let Ok(entries) = fs::read_dir(self.common.join("worktrees")) else {
            return found;
        };
        for entry in entries.flatten() {
            let admin = entry.path();
            let pointer = fs::read_to_string(admin.join("gitdir")).ok();
            let checkout = pointer.and_then(|pointer| {
                let checkout = Path::new(pointer.trim()).parent()?;
                Some(checkout.display().to_string())
            });
            let named = checkout.unwrap_or_else(|| entry.file_name().to_string_lossy().into());
            found.push((admin, format!(" в копии {named}")));
        }
        found
    }
}

/// The allocated size of a folder, `None` when the walk could not see all of it.
pub(super) fn size(folder: &Path) -> Option<u64> {
    let measured = crate::disk::measure_group(folder, &[folder]);
    let whole = measured.first().filter(|(_, (_, partial))| !partial);
    whole.map(|(_, (bytes, _))| *bytes)
}
