//! Sizes kept between scans. Measuring is nearly all of a scan's time, and most folders do
//! not change from one minute to the next: a scan with a memory measures again only what
//! the volume's change journal names. Whenever the journal cannot vouch for the time since
//! the last scan, nothing is recalled and everything is measured.
use super::changes::{self, Changes, Mark};
use crate::model::now;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

const FILE: &str = "measured.json";
/// The journal is trusted over a day at most. An older memory is measured anew.
const TRUSTED: u64 = 24 * 3600;

#[derive(Serialize, Deserialize)]
struct Saved {
    schema: u32,
    at: u64,
    mark: Mark,
    sizes: Vec<(PathBuf, u64, bool)>,
}

pub(super) struct Memory {
    file: PathBuf,
    /// The journal's position before this scan measured anything.
    mark: Option<Mark>,
    known: HashMap<PathBuf, (u64, bool)>,
    changes: Changes,
}

impl Memory {
    /// Reads what the last scan kept and asks the journal what changed since. `fresh`
    /// recalls nothing, and still leaves a memory for the next scan.
    pub(super) fn open(folder: &Path, home: &Path, roots: &[PathBuf], fresh: bool) -> Self {
        let file = folder.join(FILE);
        let mark = changes::mark(home);
        let mut memory = Self {
            file,
            mark,
            known: HashMap::new(),
            changes: Changes::default(),
        };
        if fresh {
            return memory;
        }
        let saved = fs::read(&memory.file)
            .ok()
            .and_then(|raw| serde_json::from_slice::<Saved>(&raw).ok())
            .filter(|saved| saved.schema == 1 && now().saturating_sub(saved.at) <= TRUSTED);
        let Some(saved) = saved else { return memory };
        // Everything measured lies in the home folder or under a chosen root.
        let mut watched = vec![home.to_path_buf()];
        watched.extend(roots.iter().filter(|root| !root.starts_with(home)).cloned());
        if let Some(changes) = changes::since(&saved.mark, home, &watched) {
            memory.changes = changes;
            memory.known = saved
                .sizes
                .into_iter()
                .map(|(path, bytes, partial)| (path, (bytes, partial)))
                .collect();
        }
        memory
    }

    /// The sizes of a group as the last scan measured them, when nothing in it changed since.
    pub(super) fn recall<'a>(
        &self,
        outer: &Path,
        members: &[&'a Path],
    ) -> Option<Vec<(&'a Path, (u64, bool))>> {
        if self.known.is_empty() || self.changes.touch(outer) {
            return None;
        }
        members
            .iter()
            .map(|member| self.known.get(*member).map(|usage| (*member, *usage)))
            .collect()
    }

    /// Keeps this scan's sizes for the next one. Without a journal position there is
    /// nothing the next scan could check them against.
    pub(super) fn keep(self, measured: &HashMap<PathBuf, (u64, bool)>) -> io::Result<()> {
        let Some(mark) = self.mark else {
            let _ = fs::remove_file(&self.file);
            return Ok(());
        };
        let saved = Saved {
            schema: 1,
            at: now(),
            mark,
            sizes: measured
                .iter()
                .map(|(path, (bytes, partial))| (path.clone(), *bytes, *partial))
                .collect(),
        };
        let draft = self.file.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_vec(&saved)?)?;
        fs::rename(draft, &self.file)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_group_is_recalled_and_a_changed_or_unknown_one_is_not() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (quiet, busy, app) = (home.join("quiet"), home.join("busy"), home.join("app"));
        for dir in [&quiet, &busy, &app] {
            fs::create_dir(dir).unwrap();
        }
        // The journal stores what it heard a moment later.
        let settle = || std::thread::sleep(std::time::Duration::from_millis(1500));
        settle();
        let first = Memory::open(&app, &home, &[], false);
        assert!(
            first.recall(&quiet, &[&quiet]).is_none(),
            "nothing is known yet"
        );
        let measured: HashMap<_, _> =
            [(quiet.clone(), (10, false)), (busy.clone(), (20, true))].into();
        first.keep(&measured).unwrap();

        fs::write(busy.join("new.bin"), b"x").unwrap();
        settle();
        let second = Memory::open(&app, &home, &[], false);
        assert_eq!(
            second.recall(&quiet, &[&quiet]),
            Some(vec![(quiet.as_path(), (10, false))])
        );
        assert!(
            second.recall(&busy, &[&busy]).is_none(),
            "the folder changed"
        );
        let unknown = home.join("quiet/inner");
        assert!(
            second.recall(&quiet, &[&quiet, &unknown]).is_none(),
            "a member is new"
        );
        // Asked to measure everything, a scan recalls nothing and still leaves a memory.
        let fresh = Memory::open(&app, &home, &[], true);
        assert!(fresh.recall(&quiet, &[&quiet]).is_none());
        fresh.keep(&measured).unwrap();
        // A memory that cannot be read, or is older than the journal is trusted for, is none.
        let stale = serde_json::json!({"schema": 1, "at": 5, "mark": {"event": 1, "volume": "x"}, "sizes": []});
        fs::write(app.join(FILE), stale.to_string()).unwrap();
        assert!(
            Memory::open(&app, &home, &[], false)
                .recall(&quiet, &[&quiet])
                .is_none()
        );
    }
}
