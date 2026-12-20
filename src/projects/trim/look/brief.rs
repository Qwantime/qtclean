//! The survey as the text a model reads: in English, which costs about half the tokens of
//! Russian, one row per line, rows named by the first eight characters of their ids, the way
//! the agent's brief opens a dialog. It also opens a request that has no tools, so the largest
//! folders of what no rule recognized name what lies in them. Every name from the disk stays
//! one bounded line.
use super::{
    history, local,
    reach::Unfolded,
    rows::{Row, Section, State},
    shown,
    survey::{Group, Survey},
};
use crate::{
    disk::{self, Bounds},
    host,
    model::now,
    projects::{
        history::{Store, Way},
        prompt::{ago, plain, short, size},
        records::{Mark, day},
    },
};
use std::{
    cmp::Reverse,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// A group lists this many rows, the largest first, and counts the rest.
const ROWS: usize = 60;
/// This many of the largest folders of `local` and `backups` name what they hold…
const FOLDERS: usize = 5;
/// …when they are larger than this…
const LARGE: u64 = 100_000_000;
/// …by this many of their largest children.
const CHILDREN: usize = 6;
/// A listing reads at most this many children of a folder.
const LISTED: usize = 4096;
/// The reading of a folder asks for the time after this many children.
const READ: usize = 256;
/// What the largest folders hold is measured within this time in all.
const MEASURING: Duration = Duration::from_secs(2);
/// The reason of a row that may not simply go, in at most this many characters.
const REASON: usize = 160;
/// Names of new work and settings, and ids of a ready choice, the brief lists.
const NAMES: usize = 8;
const IDS: usize = 12;

const COLUMNS: &str = "Columns: id, size on disk, state, kind, place from the project folder or a \
                       name, last change, notes.";
const LATE: &str = "Sizes inside some folders were not measured for lack of time.";
const NESTED_ONE: &str =
    "Inside it is 1 other project of the inventory: not looked at and not counted.";
const NESTED: &str = "other projects of the inventory: not looked at and not counted.";

/// What one of the largest folders holds: its largest children with their sizes, whether it
/// holds more, and whether they were measured in time. One that was not names its first
/// children by name, without sizes.
pub(in crate::projects::trim) struct Held {
    pub children: Vec<(String, Option<u64>)>,
    pub more: bool,
    pub measured: bool,
}
/// What the largest folders hold, by the id of their row.
pub(in crate::projects::trim) type Inside = HashMap<String, Held>;

fn weight(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "size unknown".into(), size)
}
fn rows(count: usize) -> String {
    match count {
        1 => "1 row".into(),
        n => format!("{n} rows"),
    }
}
/// Thousands apart, as the owner reads a count of commits.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    grouped
}
/// One line of at most `most` characters.
fn bounded(text: &str, most: usize) -> String {
    let line = plain(text, usize::MAX);
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}
/// What the board says each group is.
fn about(section: Section) -> &'static str {
    match section {
        Section::Rebuild => "builds and dependencies",
        Section::Worktrees => "linked Git checkouts",
        Section::History => "the Git store",
        Section::Agents => "session logs and files of coding agents",
        Section::Backups => "backups and recovery data",
        Section::Local => "outside Git, not recognized",
        Section::Docker => "Docker objects, for information",
        Section::Tails => "leftovers outside the folder",
    }
}
/// The project's record: the day it was made, its title, and whether QtArchitect dropped part
/// of it; or that it is not known, when its disk does not answer.
fn record(mark: Option<&Mark>) -> String {
    match mark {
        None => "Record of the project: none.".into(),
        Some(Mark::Unknown { .. }) => {
            "Record of the project: not known (its disk does not answer).".into()
        }
        Some(Mark::Present {
            at, title, partial, ..
        }) => {
            let partial = if *partial { ", partial" } else { "" };
            let title = bounded(title, 160);
            format!("Record of the project: {}, {title}{partial}.", day(*at))
        }
    }
}

/// One row: short id, size, state, kind, place, when it changed, and notes. A row that may not
/// simply go ends with its reason.
fn line(row: &Row, root: &Path, home: &Path, now: u64) -> String {
    let place = match (&row.path, &row.name) {
        (Some(path), _) => shown(root, home, path),
        (None, name) => name.clone().unwrap_or_default(),
    };
    // A row of the Git store has no size of its own: the store's is the group's.
    let size = match row.section {
        Section::History => "no size".into(),
        _ => weight(row.bytes),
    };
    let mut line = format!(
        "  {}  {}  {}  {}  {}",
        short(&row.id),
        size,
        row.state.name(),
        plain(&row.kind, 60),
        plain(&place, 300)
    );
    if let Some(at) = row.changed_at {
        line += &format!(" · changed {}", ago(at, now));
    }
    if row.restorable {
        line += " · restorable";
    }
    if let (State::Locked | State::Held, Some(reason)) = (row.state, &row.reason) {
        line += &format!(" · {}", bounded(reason, REASON));
    }
    line
}

/// The children of a folder with their sizes, the largest first, without settings and keys:
/// the listing of an unfolded row, by names only. The roots of other projects are no children
/// of it. Sizes not measured by the moment the bounds set are left out, and the first children
/// by name are named instead; the reading of the folder itself stops at that moment too.
fn children(folder: &Path, bounds: &Bounds) -> Held {
    let Ok(entries) = fs::read_dir(folder) else {
        return Held {
            children: vec![],
            more: false,
            measured: true,
        };
    };
    let late = || bounds.until.is_some_and(|until| Instant::now() >= until);
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut stopped = false;
    for entry in entries.take(LISTED + 1).flatten() {
        paths.push(entry.path());
        if paths.len().is_multiple_of(READ) && late() {
            stopped = true;
            break;
        }
    }
    let limited = stopped || paths.len() > LISTED;
    let paths = paths
        .iter()
        .take(LISTED)
        .filter(|path| !local::setting(path) && !bounds.skipped.contains(path));
    let members: Vec<&Path> = paths.map(PathBuf::as_path).collect();
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let measured = disk::measure_within(&[(folder, &members)], bounds)
        .pop()
        .flatten();
    let Some(measured) = measured else {
        let mut names: Vec<String> = members.iter().map(|path| name(path)).collect();
        names.sort();
        let more = limited || names.len() > CHILDREN;
        names.truncate(CHILDREN);
        return Held {
            children: names.into_iter().map(|name| (name, None)).collect(),
            more,
            measured: false,
        };
    };
    let named = measured.into_iter().map(|(path, (bytes, partial))| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        (name.into_owned(), (!partial).then_some(bytes))
    });
    let mut named: Vec<_> = named.collect();
    named.sort_by(|a, b| {
        let weight = |child: &(String, Option<u64>)| (Reverse(child.1.is_some()), Reverse(child.1));
        weight(a).cmp(&weight(b)).then_with(|| a.0.cmp(&b.0))
    });
    let more = limited || named.len() > CHILDREN;
    named.truncate(CHILDREN);
    Held {
        children: named,
        more,
        measured: true,
    }
}

impl Survey {
    fn rows(&self) -> impl Iterator<Item = &Row> + Clone {
        self.groups.iter().flat_map(|group| &group.rows)
    }
    /// The look at the Git store, when the project is a repository of its own.
    fn store(&self) -> Option<&Store> {
        let group = self.groups.iter().find(|g| g.id == Section::History)?;
        group.store.as_ref()?.store.as_ref()
    }
    /// The ids a ready choice takes: `squeeze` or `code`.
    pub fn preset(&self, name: &str) -> Option<&[String]> {
        match name {
            "squeeze" => Some(&self.presets.squeeze),
            "code" => Some(&self.presets.code),
            _ => None,
        }
    }
    /// The folder rows of `local` and `backups` whose children the brief names.
    fn large(&self) -> Vec<&Row> {
        let groups = self.groups.iter();
        let groups = groups.filter(|g| matches!(g.id, Section::Local | Section::Backups));
        let large = groups.flat_map(|group| &group.rows).filter(|row| {
            let folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
            row.bytes.is_some_and(|bytes| bytes > LARGE) && row.path.as_deref().is_some_and(folder)
        });
        let mut large: Vec<&Row> = large.collect();
        large.sort_by_key(|row| Reverse(row.bytes));
        large.truncate(FOLDERS);
        large
    }
    /// Measures what the largest folders hold, side by side, within the time the brief has
    /// for it. The only measuring the brief adds to the survey.
    pub(in crate::projects::trim) fn inside(&self) -> Inside {
        self.inside_by(Instant::now() + MEASURING)
    }
    /// `inside`, given up at `until`.
    pub(in crate::projects::trim) fn inside_by(&self, until: Instant) -> Inside {
        let large = self.large();
        let bounds = Bounds {
            skipped: &self.nested,
            until: Some(until),
            ..Bounds::default()
        };
        let listed = host::each(&large, |row| {
            let folder = row.path.as_deref();
            folder.map(|folder| children(folder, &bounds))
        });
        let listed = large.iter().zip(listed);
        let listed = listed.filter_map(|(row, held)| Some((row.id.clone(), held?)));
        listed.collect()
    }
    /// The survey as the text a model reads, with what the largest folders of `local` and
    /// `backups` hold. Changes nothing.
    pub fn text(&self) -> String {
        let inside = self.inside();
        self.brief(&inside, disk::volume(&self.root), now())
    }

    /// The text of the survey. `volume` is the disk's total and free bytes.
    pub(in crate::projects::trim) fn brief(
        &self,
        inside: &Inside,
        volume: Option<(u64, u64)>,
        now: u64,
    ) -> String {
        let mut text = vec![
            format!("Project {}", plain(&self.project, 160)),
            format!(
                "Folder: {} · {}",
                plain(&self.root.display().to_string(), 400),
                weight(self.bytes)
            ),
            self.git(now),
            record(self.record.as_ref()),
        ];
        match self.nested.len() {
            0 => {}
            1 => text.insert(2, NESTED_ONE.into()),
            n => text.insert(2, format!("Inside it are {n} {NESTED}")),
        }
        if let Some((total, free)) = volume {
            text.push(format!("Disk: {} free of {}.", size(free), size(total)));
        }
        text.push(COLUMNS.to_owned());
        if inside.values().any(|held| !held.measured) {
            text.push(LATE.to_owned());
        }
        text.push(String::new());
        for group in &self.groups {
            self.group(group, inside, now, &mut text);
        }
        text.push(self.stays());
        text.push(self.presets());
        text.join("\n")
    }
    fn git(&self, now: u64) -> String {
        let (base, count) = (&self.git.base, |n: Option<usize>| {
            n.map_or_else(|| "unknown".into(), |n| n.to_string())
        });
        if !base.repository {
            return "Git: not a repository.".into();
        }
        let mut said = Vec::new();
        if let Some(top) = &base.enclosing {
            said.push(format!("a folder of the repository at {}", plain(top, 400)));
        }
        let branch = base.branch.as_deref();
        let branch = branch.map(|line| line.split("...").next().unwrap_or(line));
        said.push(format!("branch {}", plain(branch.unwrap_or("unknown"), 80)));
        said.push(match self.git.last_commit_at {
            Some(at) => format!("last commit {}", ago(at, now)),
            None => "last commit unknown".into(),
        });
        said.push(format!("{} changed", count(base.changed)));
        said.push(format!("{} untracked", count(base.untracked)));
        if base.enclosing.is_none() {
            let remote = self.git.remote.as_deref().map(|remote| plain(remote, 80));
            // Git is asked for at most a thousand of them.
            let only = |n: usize| match n {
                1000.. => "1000+ commits only on this Mac".to_owned(),
                1 => "1 commit only on this Mac".to_owned(),
                n => format!("{n} commits only on this Mac"),
            };
            said.push(match (base.local_only_commits, remote) {
                (Some(0), Some(remote)) => format!("everything pushed to {remote}"),
                (Some(0), None) => "nothing to push".into(),
                (Some(n), Some(_)) => only(n),
                (Some(n), None) => format!("{}, no remote", only(n)),
                (None, _) => "pushed state unknown".into(),
            });
            said.push(format!("{} stashes", count(base.stashes)));
        }
        let mut line = format!("Git: {}.", said.join(", "));
        if let Some(store) = self.store() {
            let commits = match store.commits {
                Some(1) => "1 commit".into(),
                Some(n) => format!("{} commits", grouped(n)),
                None => "commits unknown".into(),
            };
            // The store's size is said once, in the header of its group.
            line += &format!(" Store: {commits}.");
            if let Some(cut) = &store.cut {
                let kept = match (cut.way, &cut.remote) {
                    (Way::Remote, Some(remote)) => format!("on the server {}", plain(remote, 80)),
                    (Way::Remote, None) => "on the server".into(),
                    (Way::Bundle, _) => "in the archive".into(),
                };
                line += &format!(
                    " History cut by QtClean {}; it is kept {kept}.",
                    ago(cut.time, now)
                );
            }
        }
        line
    }

    fn group(&self, group: &Group, inside: &Inside, now: u64, text: &mut Vec<String>) {
        let (id, about) = (group.id.name(), about(group.id));
        // Where the space lies; a row of no size makes it a lower bound.
        let held = match (group.bytes, group.bytes_at_least) {
            (Some(bytes), true) => format!("at least {}", size(bytes)),
            (bytes, _) => weight(bytes),
        };
        text.push(format!("{id} — {about}, {held}"));
        for row in group.rows.iter().take(ROWS) {
            text.push(line(row, &self.root, &self.home, now));
            let Some(held) = inside.get(&row.id) else {
                continue;
            };
            let named = held
                .children
                .iter()
                .map(|(name, bytes)| match held.measured {
                    true => format!("{} ({})", plain(name, 80), weight(*bytes)),
                    false => plain(name, 80),
                });
            let mut named: Vec<String> = named.collect();
            if held.more {
                named.push("…".into());
            }
            let said = match held.measured {
                true => "inside",
                false => "inside (size not measured)",
            };
            if !held.children.is_empty() {
                text.push(format!("    {said}: {}", named.join(", ")));
            }
        }
        let hidden = &group.rows[group.rows.len().min(ROWS)..];
        let more = group.more.as_ref();
        let count = hidden.len() + more.map_or(0, |more| more.count);
        if count > 0 {
            let sizes = hidden.iter().map(|row| row.bytes);
            let bytes = (sizes.chain(more.map(|more| more.bytes)))
                .try_fold(0u64, |sum, bytes| Some(sum + bytes?));
            let bytes = bytes.map(|bytes| format!(", {}", size(bytes)));
            text.push(format!(
                "  … and {count} more rows{}",
                bytes.unwrap_or_default()
            ));
        }
    }

    fn stays(&self) -> String {
        let what = match (self.git.base.repository, self.store().is_some()) {
            (true, true) => "of tracked code and documents, the Git store included",
            (true, false) => "of tracked code and documents",
            (false, _) => "of the folder outside these rows",
        };
        let mut line = format!(
            "Stays whatever is chosen: {} {what}",
            weight(self.stays.bytes)
        );
        let names = |list: &[String]| {
            let shown = list.iter().take(NAMES).map(|name| plain(name, 120));
            let mut shown: Vec<String> = shown.collect();
            if list.len() > NAMES {
                shown.push(format!("and {} more", list.len() - NAMES));
            }
            match shown.is_empty() {
                true => "none".into(),
                false => shown.join(", "),
            }
        };
        if let Some(untracked) = &self.stays.untracked {
            line += &format!("; new files: {}", names(untracked));
        }
        if let Some(settings) = &self.stays.settings {
            line += &format!("; settings outside Git: {}", names(settings));
        }
        line + "."
    }

    fn presets(&self) -> String {
        let by: HashMap<&str, &Row> = self.rows().map(|row| (row.id.as_str(), row)).collect();
        let one = |name: &str, ids: &[String]| {
            if ids.is_empty() {
                return format!("{name}: nothing");
            }
            let chosen: Vec<&Row> = ids
                .iter()
                .filter_map(|id| by.get(id.as_str()).copied())
                .collect();
            // Packing frees what it frees: no row of the store has a size.
            let packs = chosen.iter().any(|row| row.kind == history::COMPACT);
            let sizes = chosen.iter().filter(|row| row.section != Section::History);
            let bytes = sizes
                .map(|row| row.bytes)
                .try_fold(0u64, |sum, b| Some(sum + b?));
            let pack = if packs {
                " and packing the Git store"
            } else {
                ""
            };
            let mut listed: Vec<&str> = ids.iter().take(IDS).map(|id| short(id)).collect();
            if ids.len() > IDS {
                listed.push("…");
            }
            format!(
                "{name} {}{pack} ({}: {})",
                weight(bytes),
                rows(ids.len()),
                listed.join(", ")
            )
        };
        let squeeze = one("squeeze", &self.presets.squeeze);
        let code = one("code", &self.presets.code);
        format!("Presets: {squeeze}; {code}.")
    }
}

impl Unfolded {
    /// The children of an unfolded folder row, one per line, as the brief lists rows.
    pub(in crate::projects::trim) fn brief(&self, now: u64) -> String {
        let mut text = vec![format!("Inside: {}.", rows(self.rows.len()))];
        let listed = self.rows.iter().take(ROWS);
        text.extend(listed.map(|row| line(row, &self.root, &self.home, now)));
        let hidden = self.rows.len().saturating_sub(ROWS);
        let count = hidden + self.more.as_ref().map_or(0, |more| more.count);
        if count > 0 {
            text.push(format!("  … and {count} more rows"));
        }
        text.join("\n")
    }
}
