//! Sizes kept between scans. Measuring is nearly all of a scan's time, and most folders do
//! not change from one minute to the next: a scan with a memory measures again only what
//! the volume's change journal names. Whenever the journal cannot vouch for the time since
//! the last scan, nothing is recalled and everything is measured. Nor does a scan wait for
//! the journal, which after a busy hour takes longer to answer than measuring everything: it
//! measures what the journal has not cleared yet, and recalls what it clears meanwhile.
use super::changes::{self, Changes, Journal, Mark};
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
/// The journal's answer about the time since the last scan.
pub(super) trait Answer: Sync {
    /// What changed, once the journal has answered.
    fn changes(&self) -> Option<&Changes>;
}
impl Answer for Journal {
    fn changes(&self) -> Option<&Changes> {
        self.answer()
    }
}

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
    /// What the journal says changed since the last scan, once it has answered.
    answer: Option<Box<dyn Answer>>,
}

impl Memory {
    /// Reads what the last scan kept and starts asking the journal what changed since. `fresh`
    /// recalls nothing, and still leaves a memory for the next scan.
    pub(super) fn open(folder: &Path, home: &Path, roots: &[PathBuf], fresh: bool) -> Self {
        let file = folder.join(FILE);
        let mark = changes::mark(home);
        let mut memory = Self {
            file,
            mark,
            known: HashMap::new(),
            answer: None,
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
        let remembered = saved.sizes.iter().map(|(path, ..)| path.clone());
        if let Some(journal) = changes::listen(&saved.mark, home, &watched, remembered) {
            memory.answer = Some(Box::new(journal));
            memory.known = saved
                .sizes
                .into_iter()
                .map(|(path, bytes, partial)| (path, (bytes, partial)))
                .collect();
        }
        memory
    }

    /// The sizes of a group as the last scan measured them, when the journal has answered and
    /// names no change in it since.
    pub(super) fn recall<'a>(
        &self,
        outer: &Path,
        members: &[&'a Path],
    ) -> Option<Vec<(&'a Path, (u64, bool))>> {
        let changes = self.answer.as_ref()?.changes()?;
        if changes.touch(outer) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Finding, Group, Verdict},
        scan::changes::Heard,
    };
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// A journal that answers once it has been asked `after` times.
    struct Answered {
        changes: Changes,
        after: usize,
        asked: AtomicUsize,
    }
    impl Answer for Answered {
        fn changes(&self) -> Option<&Changes> {
            (self.asked.fetch_add(1, Relaxed) >= self.after).then_some(&self.changes)
        }
    }
    fn answered(changes: Changes, after: usize) -> Box<Answered> {
        let asked = AtomicUsize::new(0);
        Box::new(Answered {
            changes,
            after,
            asked,
        })
    }
    /// A journal still replaying its history when everything is measured.
    struct Replaying;
    impl Answer for Replaying {
        fn changes(&self) -> Option<&Changes> {
            None
        }
    }

    /// Two folders under a home, each with a file, as findings; the sizes a memory holds for
    /// them, which differ from what they hold on disk.
    fn two(home: &Path) -> (Vec<Finding>, HashMap<PathBuf, (u64, bool)>) {
        let rows = ["one/node_modules", "two/node_modules"].map(|name| {
            let folder = home.join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("index.js"), vec![1; 10_000]).unwrap();
            let (group, verdict) = (Group::Packages, Verdict::Review);
            Finding::new(
                "node-modules",
                "deps",
                group,
                verdict,
                Some(&folder),
                vec![],
            )
        });
        let known = rows
            .iter()
            .map(|row| (row.location().unwrap().to_owned(), (7, false)))
            .collect();
        (rows.into(), known)
    }
    /// What a scan with this memory measured: the sizes it reports, and how many groups of how
    /// many it recalled.
    fn scanned(home: &Path, rows: Vec<Finding>, memory: Memory) -> (Vec<u64>, (usize, usize)) {
        let (rows, recalled) = super::super::measure_all(rows, &[], home, Some(memory));
        let sizes = rows.iter().map(|row| {
            let row = serde_json::to_value(row).unwrap();
            row["bytes"].as_u64().unwrap()
        });
        (sizes.collect(), recalled)
    }
    fn memory(app: &Path, known: HashMap<PathBuf, (u64, bool)>, answer: Box<dyn Answer>) -> Memory {
        Memory {
            file: app.join(FILE),
            mark: None,
            known,
            answer: Some(answer),
        }
    }

    /// However many events the journal names under one remembered folder, that folder is
    /// measured once and every other one is recalled; events under a folder no finding covers,
    /// such as one made and removed since, cost nothing to measure.
    #[test]
    fn many_events_under_one_remembered_folder_measure_it_once() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (rows, known) = two(&home);
        let mut heard = Heard::new(known.keys().cloned());
        let busy = home.join("one/node_modules");
        for n in 0..1_000_000 {
            heard.hear(&busy.join(format!("pkg{}/lib", n % 5_000)), n % 7 == 0);
            heard.hear(&home.join(format!("Library/Caches/churn/c{n}")), false);
        }
        // The busy folder alone: a change in it, and one below it that the journal did not name.
        assert_eq!(heard.kept(), 2);
        let answer = answered(heard.changes(), 0);
        let (sizes, recalled) = scanned(&home, rows, memory(&home, known, answer));
        assert_eq!(recalled, (1, 2));
        let busy = sizes.iter().filter(|bytes| **bytes != 7).count();
        assert_eq!(busy, 1, "{sizes:?}");
    }

    /// A journal that has not answered by the time everything is measured is not waited for:
    /// everything is measured, as without a memory.
    #[test]
    fn a_journal_that_has_not_answered_in_time_measures_everything() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (rows, known) = two(&home);
        let (sizes, recalled) = scanned(&home, rows, memory(&home, known, Box::new(Replaying)));
        assert_eq!(recalled, (0, 2));
        assert!(sizes.iter().all(|bytes| *bytes != 7), "{sizes:?}");
    }

    /// A journal that answers while both folders are being measured, a few dozen directories
    /// into their walks, spares what is left of them: they are recalled.
    #[test]
    fn a_journal_that_answers_while_measuring_spares_the_rest() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (rows, known) = two(&home);
        for folder in known.keys() {
            for n in 0..60 {
                fs::create_dir_all(folder.join(format!("pkg{n}/lib"))).unwrap();
            }
        }
        // Both are set to be measured, and both walks are under way when the answer comes.
        let answer = answered(Changes::default(), 30);
        let (sizes, recalled) = scanned(&home, rows, memory(&home, known, answer));
        assert_eq!(recalled, (2, 2));
        assert!(sizes.iter().all(|bytes| *bytes == 7), "{sizes:?}");
    }

    #[cfg(target_os = "macos")]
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
        // The scan does not wait for the journal; the test does.
        let answer = second.answer.as_deref().expect("a journal to listen to");
        for _ in 0..100 {
            if answer.changes().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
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
