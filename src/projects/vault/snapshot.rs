//! A snapshot as restic lists it, and the tags by which the vault knows what it holds.

use super::{process::Watch, restic::Restic};
use serde::{Deserialize, Serialize};
use std::{io, path::Path, time::Duration};

/// A listing never takes a lock, so it works beside a running backup. The limit keeps it from
/// hanging on a repository that stopped answering.
const LISTING: Duration = Duration::from_secs(60);

/// A tag `key:value`. restic separates tags with commas, so a value keeps its own escaped.
pub(super) fn tag(key: &str, value: &str) -> String {
    format!("{key}:{}", value.replace('%', "%25").replace(',', "%2C"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Project,
    Volume,
    /// The Git history cut from a project: without it that history cannot come back.
    History,
}
/// The figures restic records when it saves a snapshot. A count that restic leaves out is
/// zero.
#[derive(Clone, Copy, Deserialize)]
pub(super) struct Summary {
    #[serde(rename = "total_files_processed", default)]
    pub files: u64,
    #[serde(rename = "total_bytes_processed", default)]
    pub bytes: u64,
    /// New data after deduplication, before compression.
    #[serde(rename = "data_added", default)]
    pub added: u64,
    /// What the repository grew by.
    #[serde(rename = "data_added_packed", default)]
    pub stored: u64,
}
#[derive(Deserialize)]
pub(super) struct Snapshot {
    id: String,
    short_id: String,
    time: String,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    summary: Option<Summary>,
}
/// One row of the list for the owner.
#[derive(Serialize)]
pub struct Row {
    id: String,
    short_id: String,
    time: String,
    kind: Kind,
    project: Option<String>,
    volume: Option<String>,
    label: Option<String>,
    paths: Vec<String>,
    tags: Vec<String>,
    files: Option<u64>,
    bytes: Option<u64>,
    added_bytes: Option<u64>,
    stored_bytes: Option<u64>,
}
impl Snapshot {
    /// The one snapshot with this id. restic itself only skips an id it does not know, so an
    /// operation on a single snapshot starts here.
    pub(super) fn find(restic: &Restic, id: &str) -> io::Result<Self> {
        let hexadecimal = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if !(8..=64).contains(&id.len()) || !id.bytes().all(hexadecimal) {
            return Err(io::Error::other(format!(
                "«{id}» не похоже на идентификатор снимка: нужны 8–64 шестнадцатеричных знака."
            )));
        }
        let mut found: Vec<Self> = restic.json(&["--no-lock", "snapshots", id], Some(LISTING))?;
        match (found.pop(), found.is_empty()) {
            (Some(only), true) => Ok(only),
            _ => Err(io::Error::other(format!(
                "Снимок {id} не найден в хранилище."
            ))),
        }
    }
    /// Every snapshot of the repository, oldest first, or only those of one project folder.
    pub(super) fn list(
        restic: &Restic,
        project: Option<&str>,
        limit: Duration,
    ) -> io::Result<Vec<Self>> {
        let filter = project.map(|name| tag("project", name));
        let mut args = vec!["--no-lock", "snapshots"];
        if let Some(filter) = &filter {
            args.extend(["--tag", filter]);
        }
        restic.json(&args, Some(limit))
    }
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    pub(super) fn short_id(&self) -> &str {
        &self.short_id
    }
    pub(super) fn time(&self) -> &str {
        &self.time
    }
    pub(super) fn bytes(&self) -> Option<u64> {
        self.summary.map(|summary| summary.bytes)
    }
    pub(super) fn tagged(&self, key: &str) -> Option<String> {
        let value = self
            .tags
            .iter()
            .find_map(|tag| tag.strip_prefix(key)?.strip_prefix(':'))?;
        Some(value.replace("%2C", ",").replace("%25", "%"))
    }
    /// A volume snapshot holds one tar stream under `/docker-volumes`. Snapshots the owner
    /// made by hand before the vault existed have that path without the tag. A history is
    /// QtClean's when it carries QtClean's tag too: one the owner tagged by hand is a project.
    pub(super) fn kind(&self) -> Kind {
        let stream = |path: &String| path.starts_with("/docker-volumes/");
        let tagged = |name: &str| self.tags.iter().any(|tag| tag == name);
        if tagged("qtclean") && tagged("history") {
            Kind::History
        } else if self.tags.iter().any(|tag| tag == "docker-volume")
            || (!self.paths.is_empty() && self.paths.iter().all(stream))
        {
            Kind::Volume
        } else {
            Kind::Project
        }
    }
    /// The single path the snapshot was taken of.
    pub(super) fn source(&self) -> io::Result<&Path> {
        match self.paths.as_slice() {
            [only] => Ok(Path::new(only)),
            _ => Err(io::Error::other(format!(
                "Снимок {} охватывает несколько путей. Разверните его командой restic.",
                self.short_id
            ))),
        }
    }
    pub(super) fn row(self) -> Row {
        Row {
            kind: self.kind(),
            project: self.tagged("project"),
            volume: self.tagged("volume"),
            label: self.tagged("label"),
            files: self.summary.map(|summary| summary.files),
            bytes: self.summary.map(|summary| summary.bytes),
            added_bytes: self.summary.map(|summary| summary.added),
            stored_bytes: self.summary.map(|summary| summary.stored),
            id: self.id,
            short_id: self.short_id,
            time: self.time,
            paths: self.paths,
            tags: self.tags,
        }
    }
}

/// The list for the owner.
pub fn snapshots(config: &Path, project: Option<&str>) -> io::Result<Vec<Row>> {
    let _stop = Watch::start();
    let restic = Restic::open(config)?;
    let listed = Snapshot::list(&restic, project, LISTING)?;
    Ok(listed.into_iter().map(Snapshot::row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(paths: &[&str], tags: &[&str]) -> Snapshot {
        serde_json::from_value(json!({
            "id": "1b0e75d0aa6c", "short_id": "1b0e75d0", "time": "2026-12-06T19:25:39+03:00",
            "paths": paths, "tags": tags,
        }))
        .unwrap()
    }

    #[test]
    fn a_tag_value_keeps_its_commas() {
        let label = "перед чисткой, 100% готово";
        let written = tag("label", label);
        assert_eq!(written, "label:перед чисткой%2C 100%25 готово");
        assert!(!written.contains(','));
        let row = snapshot(
            &["/Work/shop"],
            &["qtclean", "project:My%2C shop", &written],
        )
        .row();
        assert_eq!(row.label.as_deref(), Some(label));
        assert_eq!(row.project.as_deref(), Some("My, shop"));
        assert_eq!(row.kind, Kind::Project);
        assert_eq!((row.volume, row.files), (None, None));
    }

    #[test]
    fn a_volume_is_known_by_its_tag_or_by_where_its_stream_is_kept() {
        let ours = snapshot(&["/docker-volumes/pg.tar"], &["docker-volume", "volume:pg"]);
        assert_eq!(ours.kind(), Kind::Volume);
        assert_eq!(ours.tagged("volume").as_deref(), Some("pg"));
        assert_eq!(
            snapshot(&["/docker-volumes/pg.tar"], &[]).kind(),
            Kind::Volume
        );
        assert_eq!(
            snapshot(&["/Work/docker-volumes/x"], &[]).kind(),
            Kind::Project
        );
        assert_eq!(snapshot(&[], &[]).kind(), Kind::Project);
        let folder = ["/Work/shop/.git/qtclean-history"];
        let history = snapshot(&folder, &["qtclean", "history", "project:shop"]);
        assert_eq!(history.kind(), Kind::History);
        assert_eq!(serde_json::to_value(history.row().kind).unwrap(), "history");
        // A snapshot the owner tagged so by hand is not one of QtClean's histories.
        assert_eq!(
            snapshot(&["/Work/notes"], &["history"]).kind(),
            Kind::Project
        );
        assert!(snapshot(&["/a", "/b"], &[]).source().is_err());
        assert_eq!(ours.source().unwrap(), Path::new("/docker-volumes/pg.tar"));
    }
}
