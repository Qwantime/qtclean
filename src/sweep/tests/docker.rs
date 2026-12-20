//! Docker's build cache as a group, with a fake `docker` given by its path: the engine runs
//! programs with a fixed PATH on macOS, so a fake there would never be seen.
use super::super::{
    apply::{self, Hooks},
    docker::{self, Cache, LATE, Probe, STOPPED, TITLE},
    places::Kind,
};
use crate::host::Activity;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;

/// What `buildx du` lists: a cache record, one in use, a cache mount, and the builder's own
/// records, which a prune without `--all` keeps. Sizes come as numbers and as words.
const DU: &str = r#"{"ID":"a1","Type":"regular","InUse":false,"Reclaimable":true,"Shared":false,"Size":1000000000}
{"ID":"a2","Type":"regular","InUse":true,"Reclaimable":false,"Shared":false,"Size":"400MB"}
{"ID":"a3","Type":"exec.cachemount","InUse":false,"Reclaimable":true,"Size":"500MB"}
{"ID":"a4","Type":"frontend","InUse":false,"Reclaimable":true,"Size":"70MB"}
{"ID":"a5","Type":"internal","InUse":false,"Reclaimable":true,"Size":"30MB"}
"#;
/// What is left after a prune: what was in use and the builder's own records.
const AFTER: &str = r#"{"ID":"a2","Type":"regular","InUse":true,"Reclaimable":false,"Size":"400MB"}
{"ID":"a4","Type":"frontend","InUse":false,"Reclaimable":true,"Size":"70MB"}
{"ID":"a5","Type":"internal","InUse":false,"Reclaimable":true,"Size":"30MB"}
"#;

struct Fake {
    _dir: TempDir,
    dir: PathBuf,
    home: PathBuf,
    report: PathBuf,
}
impl Fake {
    /// A home with Docker set up, and a `docker` that answers through a socket that exists.
    fn new(pause: Option<u64>) -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let home = root.join("home");
        fs::create_dir_all(home.join(".docker")).unwrap();
        fs::write(root.join("docker.sock"), b"").unwrap();
        fs::write(root.join("du.json"), DU).unwrap();
        fs::write(root.join("after.json"), AFTER).unwrap();
        let at = root.display();
        let wait = pause.map_or(String::new(), |s| format!("sleep {s}; "));
        let script = format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{at}/calls'
if [ "$1" = context ]; then {wait}printf 'fake\nunix://{at}/docker.sock\n'; exit 0; fi
case "$*" in
  "--context fake buildx inspect fake")
    printf 'Name: fake\nDriver: docker\nEndpoint: fake\nStatus: running\n' ;;
  "--context fake buildx du --builder fake --format json") cat '{at}/du.json' ;;
  "--context fake buildx prune --builder fake --force")
    printf 'ID\tRECLAIMABLE\tSIZE\nTotal:\t1.5GB\n'; cp '{at}/after.json' '{at}/du.json' ;;
  *) exit 1 ;;
esac
"#
        );
        let tool = root.join("docker");
        fs::write(&tool, script).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let report = root.join("last.json");
        let saved =
            json!({"schema": 1, "scan_id": "s", "roots": [], "projects": [], "findings": []});
        fs::write(&report, saved.to_string()).unwrap();
        Self {
            _dir: dir,
            dir: root,
            home,
            report,
        }
    }
    fn probe(&self) -> Probe {
        Probe {
            tool: self.dir.join("docker").display().to_string(),
            limit: Duration::from_secs(8),
        }
    }
    fn calls(&self) -> Vec<String> {
        let text = fs::read_to_string(self.dir.join("calls")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
    fn apply(&self, take: &[String]) -> Value {
        let mut look = || Ok(Activity::fixed(&[]));
        let mut recycle = |_: &Path| -> std::io::Result<Option<PathBuf>> { panic!("no Trash") };
        let hooks = Hooks {
            look: &mut look,
            recycle: &mut recycle,
            fresh: Duration::from_secs(3600),
            docker: self.probe(),
        };
        let receipt = apply::run(&self.report, "s", &self.home, false, take, hooks).unwrap();
        serde_json::to_value(receipt).unwrap()
    }
}

#[test]
fn sizes_come_as_numbers_or_as_docker_words() {
    for (said, bytes) in [
        (json!(1000), Some(1000)),
        (json!("512B"), Some(512)),
        (json!("4.096kB"), Some(4_096)),
        (json!("12.3MB"), Some(12_300_000)),
        (json!("1.2GB"), Some(1_200_000_000)),
        (json!("2TB"), Some(2_000_000_000_000)),
        (json!("0B"), Some(0)),
        (json!("lots"), None),
        (json!(null), None),
    ] {
        assert_eq!(docker::bytes(&said), bytes, "{said}");
    }
}

#[test]
fn a_prune_gives_back_what_nothing_uses_and_not_the_builders_own_records() {
    let records = docker::records(DU.as_bytes()).unwrap();
    assert_eq!(docker::reclaimable(&records), 1_500_000_000);
    assert_eq!(docker::total(&records), 2_000_000_000);
}

#[test]
fn the_group_is_absent_without_docker_and_denied_when_it_does_not_answer() {
    let fake = Fake::new(None);
    // No Docker set up in this home: nothing is asked and the group is not there.
    let bare = fake.dir.join("bare");
    fs::create_dir_all(&bare).unwrap();
    assert_eq!(docker::measure(&fake.probe().tool, &bare), Cache::Absent);
    assert!(fake.calls().is_empty());
    assert!(docker::group(&Cache::Absent).is_none());
    // No `docker` program.
    let missing = fake.dir.join("nowhere/docker").display().to_string();
    assert_eq!(docker::measure(&missing, &fake.home), Cache::Absent);
    // Docker is not running: its socket is gone.
    fs::remove_file(fake.dir.join("docker.sock")).unwrap();
    let stopped = docker::measure(&fake.probe().tool, &fake.home);
    assert_eq!(stopped, Cache::Denied(STOPPED, Some("fake".into())));
    let group = serde_json::to_value(docker::group(&stopped).unwrap()).unwrap();
    assert_eq!(
        group,
        json!({"id": "docker", "way": "delete", "state": "looked", "bytes": 0,
            "denied": STOPPED, "cause": "other", "more": null, "rows": []})
    );
}

#[test]
fn docker_that_answers_too_late_does_not_hold_the_board() {
    let fake = Fake::new(Some(3));
    let probe = Probe {
        limit: Duration::from_millis(500),
        ..fake.probe()
    };
    let started = std::time::Instant::now();
    assert_eq!(probe.start(&fake.home).wait(), Cache::Denied(LATE, None));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn docker_that_answers_is_one_row_without_a_path() {
    let fake = Fake::new(None);
    let cache = fake.probe().start(&fake.home).wait();
    assert_eq!(
        cache,
        Cache::Measured {
            context: "fake".into(),
            reclaimable: 1_500_000_000,
            total: 2_000_000_000
        }
    );
    let group = serde_json::to_value(docker::group(&cache).unwrap()).unwrap();
    assert_eq!(
        (&group["id"], &group["way"]),
        (&json!("docker"), &json!("delete"))
    );
    assert_eq!(group["bytes"], 1_500_000_000);
    let row = &group["rows"][0];
    assert_eq!(
        row,
        &json!({"id": docker::row_id("fake"), "name": TITLE, "path": null,
            "bytes": 1_500_000_000u64, "changed_at": null, "state": "free", "reason": null,
            "smart": false, "bundle": null})
    );
    // Nothing to give back: the group is there, empty.
    let none = Cache::Measured {
        context: "fake".into(),
        reclaimable: 0,
        total: 400,
    };
    let empty = docker::group(&none).unwrap();
    assert!(serde_json::to_value(empty).unwrap()["rows"] == json!([]));
}

/// Whether a run has Docker's row to take: the sweep offers the group on macOS only.
fn offered() -> bool {
    Kind::offered().contains(&Kind::Docker)
}

#[test]
fn the_run_prunes_the_contexts_own_builder_without_all_and_reports_what_went() {
    if !offered() {
        return;
    }
    let fake = Fake::new(None);
    let id = docker::row_id("fake");
    let receipt = fake.apply(std::slice::from_ref(&id));
    assert_eq!(
        receipt["deleted"],
        json!([{"id": id, "path": null, "bytes": 1_500_000_000u64}]),
        "{receipt}"
    );
    assert_eq!(receipt["freed"], 1_500_000_000);
    let prunes: Vec<String> = fake
        .calls()
        .into_iter()
        .filter(|call| call.contains("prune"))
        .collect();
    assert_eq!(
        prunes,
        ["--context fake buildx prune --builder fake --force"]
    );
    assert!(!fake.calls().iter().any(|call| call.contains("--all")));
}

#[test]
fn a_run_finds_docker_stopped_and_keeps_the_row_with_the_reason() {
    if !offered() {
        return;
    }
    let fake = Fake::new(None);
    fs::remove_file(fake.dir.join("docker.sock")).unwrap();
    let id = docker::row_id("fake");
    let receipt = fake.apply(std::slice::from_ref(&id));
    assert_eq!(
        receipt["kept"],
        json!([{"id": id, "path": null, "reason": STOPPED}])
    );
    assert!(receipt["deleted"].as_array().unwrap().is_empty());
    assert!(!fake.calls().iter().any(|call| call.contains("prune")));
}
