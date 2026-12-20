//! One look at everything the removal depends on: the inventory, the disk, Git, Docker, the
//! archive and the open files. Composing the plan from these facts needs no further look.
use super::{
    Request,
    keep::{Given, Held, Keep, Keeping},
};
use crate::{
    cleanup::metadata_stamp,
    disk,
    docker::compose::{self, Estate, Seen},
    host::Activity,
    model::{Group, Verdict},
    owner::{self, Parting},
    projects::{
        libraries::Evidence,
        sessions::{Own, mixed},
    },
    scope::{Row, Snapshot},
    vault::{self, Readiness},
    worktrees::{
        self, Linked,
        git::{self, Git},
    },
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

pub(super) enum Docker {
    /// No engine on this host.
    Absent,
    /// The engine is not running. `listed` tells whether the inventory has Docker objects of
    /// the project: their volumes could not be saved now.
    Stopped {
        listed: bool,
    },
    Listed(Estate),
}

pub(super) struct Facts {
    pub scan: String,
    pub project: String,
    pub root: PathBuf,
    /// The metadata stamp of the root folder itself.
    pub stamp: String,
    pub bytes: Option<u64>,
    pub git: Git,
    pub archive: Readiness,
    /// The repository or the app's own folder lies inside the root and would go to the Trash
    /// with it.
    pub archive_inside: bool,
    /// Folders inside the root that a build or an install restores, with their sizes.
    /// Each with its size, and whether that was measured only in part.
    pub excluded: BTreeMap<PathBuf, (Option<u64>, bool)>,
    pub docker: Docker,
    /// Linked Git checkouts outside the root.
    pub worktrees: Vec<Checkout>,
    pub leftovers: Vec<Parting>,
    pub sessions: Vec<Parting>,
    /// A process has files open in the root.
    pub busy: bool,
    /// What other projects' manifests prove or mention of the root.
    pub evidence: Evidence,
    /// Where the list of those manifests falls short.
    pub limits: Vec<crate::model::Limit>,
    /// What stands in for the project once it is gone.
    pub keep: Keeping,
}

/// A dependency or build folder inside the root that the inventory lists and Git does not
/// track. A tracked folder may hold uncommitted changes, so it goes into the snapshot.
fn restorable(row: &Row, path: &Path, root: &Path) -> bool {
    matches!(row.group, Some(Group::Build | Group::Packages))
        && row.verdict != Verdict::Protected
        && path != root
        && path.starts_with(root)
        && !disk::preserved(path)
        && disk::physical(path)
        && path.is_dir()
        && owner::tracked(path).is_ok_and(|tracked| !tracked)
}

fn context(what: &str) -> impl Fn(io::Error) -> io::Error {
    move |failure| io::Error::other(format!("{what}: {failure}"))
}

/// `keep` is the owner's choice; without one it is the archive when the archive is set up.
/// A linked checkout outside the root, with what moving it to the Trash depends on.
pub(super) struct Checkout {
    pub linked: Linked,
    /// Its folder is gone.
    pub gone: bool,
    /// Its folder is there, but Git spells its path otherwise than the disk: through a link,
    /// or in other letters. The checks below are of the folder on the disk.
    pub unresolved: bool,
    /// It lies on another disk than the project's folder, and goes to another Trash.
    pub elsewhere: bool,
    /// A process uses its files or works in it.
    pub busy: bool,
    /// It lies outside the home folder.
    pub outside: bool,
    /// What of the owner's lies inside it: the archive, the app's folder, the folder of records
    /// or another project of the inventory.
    pub holds: Option<String>,
}

/// `given` is the export a second look is handed, so that it does not read the file again.
pub(super) fn observe(
    request: &Request,
    keep: Option<&Keep>,
    given: Option<Given>,
) -> io::Result<Facts> {
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let project = snapshot.project(request.project)?;
    snapshot.check_structure(project, request.home)?;
    let root = project.path.as_path();
    if !root.is_dir() {
        return Err(io::Error::other("Корень проекта не папка."));
    }
    let activity = Activity::observe().map_err(context("Открытые файлы не проверены"))?;

    // Session logs of this project alone, and those another project is linked to as well.
    let (mut logs, mut shared) = (BTreeMap::new(), BTreeMap::new());
    let (mut excluded, mut listed) = (BTreeMap::new(), false);
    for (row, relation) in snapshot.linked(project) {
        listed |= row.rule.starts_with("docker-");
        let Some(path) = row.path.as_deref() else {
            continue;
        };
        if relation == "session_log" && !path.starts_with(root) {
            let logs = if snapshot.shared(row) {
                &mut shared
            } else {
                &mut logs
            };
            logs.insert(path.to_owned(), (row.bytes, row.partial));
        } else if restorable(row, path, root) {
            excluded.insert(path.to_owned(), (row.bytes, row.partial));
        }
    }
    let paths: Vec<PathBuf> = logs.keys().cloned().collect();
    let (mut leftovers, mut sessions) = owner::parting(&snapshot, root, request.home, &paths)?;
    for log in &mut sessions {
        (log.bytes, log.partial) = logs.get(&log.path).copied().unwrap_or((None, false));
    }
    // A folder of logs that may hold another working folder's logs too stays, whatever
    // stands in for the project, for the reason the board gives.
    let own_logs = Own::of(&snapshot, project);
    for log in &mut sessions {
        if let Some(mixed) = mixed(&log.path, &own_logs) {
            log.token = None;
            log.reason = Some(mixed.said(request.home));
        }
    }
    sessions.extend(shared.into_iter().map(|(path, (bytes, partial))| Parting {
        path,
        bytes,
        partial,
        token: None,
        reason: Some("Журнал связан и с другим проектом.".into()),
    }));
    // What the removal itself stands on must outlive it: the archive, and the app's folder
    // with the inventory.
    let archive = vault::readiness(request.config);
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut own = vec![real(request.config), real(request.report)];
    own.extend(archive.repo.as_deref().map(|repo| real(Path::new(repo))));
    // The folder of records and exports is the owner's data too, wherever it lies.
    own.push(real(&crate::projects::records::folder(
        request.config,
        request.home,
    )));
    let holds_own = |path: &Path| own.iter().any(|kept| kept.starts_with(path));
    for object in leftovers.iter_mut().chain(&mut sessions) {
        if holds_own(&object.path) {
            object.token = None;
            object.reason = Some("Здесь лежит архив или папка QtClean.".into());
        }
    }

    let docker = match compose::survey(root).map_err(context("Docker не ответил"))? {
        Seen::Absent => Docker::Absent,
        Seen::Stopped => Docker::Stopped { listed },
        Seen::Listed(mut estate) => {
            // The engine lists a volume without its size. The inventory has measured it.
            for member in &mut estate.members {
                let measured = || snapshot.measured(&member.row()?);
                member.bytes = member.bytes.or_else(measured);
            }
            Docker::Listed(estate)
        }
    };
    // A repository of its own, with a working tree or bare, has linked checkouts that would
    // be left without it. A folder of a larger repository has none.
    let worktrees = if git::own(root) {
        let linked = worktrees::linked(root, snapshot.roots(), &activity);
        let mut linked = linked.map_err(context("Git не перечислил рабочие копии"))?;
        linked.retain(|checkout| !checkout.path.starts_with(root));
        #[cfg(unix)]
        let disk = |path: &Path| {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(path).map(|seen| seen.dev()).ok()
        };
        #[cfg(not(unix))]
        let disk = |_: &Path| None::<u64>;
        let seen = |linked: Linked| {
            // Each checkout is resolved once, and every check is of its folder on the disk.
            let there = fs::symlink_metadata(&linked.path).is_ok();
            let real = linked.path.canonicalize().ok();
            let unresolved = there && real.as_deref() != Some(linked.path.as_path());
            let path = real.unwrap_or_else(|| linked.path.clone());
            let elsewhere = match (disk(&path), disk(root)) {
                (Some(checkout), Some(project)) => there && checkout != project,
                _ => false,
            };
            let inside = |kept: &&PathBuf| kept.starts_with(&path);
            let other = snapshot.project_inside(&path, root);
            let holds = match own.iter().find(inside) {
                Some(kept) => Some(format!(
                    "архив, папка QtClean или папка записей: {}",
                    kept.display()
                )),
                None => other.map(|project| format!("другой проект: {}", project.display())),
            };
            Checkout {
                gone: !there,
                unresolved,
                elsewhere,
                busy: activity.uses(&path),
                outside: !path.starts_with(request.home),
                holds,
                linked,
            }
        };
        linked.into_iter().map(seen).collect()
    } else {
        vec![]
    };
    // The project's own linked checkouts hold copies of its manifests, and go with it.
    let checkouts: Vec<PathBuf> = worktrees
        .iter()
        .map(|checkout| checkout.linked.path.clone())
        .collect();
    let (evidence, limits) = snapshot.dependants(root, &checkouts);
    let archive_inside = own.iter().any(|kept| kept.starts_with(root));
    let measured = disk::measure_group(root, &[root]);
    let keep = match keep.cloned() {
        Some(keep) => keep,
        None => Keep::Archive,
    };
    let keep = match keep {
        Keep::Archive => Keeping::Archive,
        Keep::Nothing => Keeping::Nothing,
        Keep::Export(file) => {
            let mut held = Held::read(&file, given, root, &excluded);
            let ours = match &docker {
                Docker::Listed(estate) => estate.members.iter(),
                _ => [].iter(),
            };
            let ours = ours.filter(|member| member.kind == compose::Kind::Volume);
            held.print(&ours.map(|volume| volume.id.clone()).collect::<Vec<_>>());
            Keeping::Export(Box::new(held))
        }
    };
    Ok(Facts {
        scan: request.scan.into(),
        project: project.id.clone(),
        stamp: metadata_stamp(root)?,
        bytes: measured
            .first()
            .and_then(|(_, (bytes, partial))| (!partial).then_some(*bytes)),
        git: git::observe(root),
        archive,
        archive_inside,
        excluded,
        docker,
        worktrees,
        leftovers,
        sessions,
        busy: activity.uses(root),
        evidence,
        limits,
        keep,
        root: root.to_owned(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::model::digest;
    use serde_json::json;
    use std::fs;

    #[test]
    fn a_root_outside_the_structural_bounds_is_refused_whatever_the_archive_holds() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for folder in [
            "Work/atlas/api",
            "Work/backups/old",
            "Work/solo",
            "Elsewhere/tool",
        ] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        std::os::unix::fs::symlink(home.join("Work/solo"), home.join("Work/alias")).unwrap();
        // The first six are out of bounds: a scanned root itself, a folder that holds another
        // project, a preserved name, a link, a folder outside the scanned roots, a missing one.
        let projects = [
            "Work",
            "Work/atlas",
            "Work/backups/old",
            "Work/alias",
            "Elsewhere/tool",
            "Work/gone",
            "Work/atlas/api",
            "Work/solo",
        ];
        // Docker rows and protected data refuse a plain move to the Trash, and only that.
        let links = json!([{"finding_id": "volume", "relation": "compose"},
            {"finding_id": "dumps", "relation": "directory"}]);
        let findings = json!([
            {"id": "volume", "rule": "docker-volume", "action": null, "verdict": "protected"},
            {"id": "dumps", "rule": "backups", "path": home.join("Work/solo/backups"),
                "action": null, "verdict": "protected"}]);
        let id = |name: &&str| digest(home.join(name).as_os_str().as_encoded_bytes());
        let listed = projects
            .iter()
            .map(|name| json!({"id": id(name), "path": home.join(name), "links": links}));
        let saved = json!({"schema": 1, "scan_id": "scan-1", "roots": [home.join("Work")],
            "projects": listed.collect::<Vec<_>>(), "findings": findings});
        let (report, app) = (home.join("last.json"), home.join("app"));
        fs::write(&report, saved.to_string()).unwrap();
        let refusal = |project: &str| {
            let request = Request {
                report: &report,
                scan: "scan-1",
                project,
                config: &app,
                home: &home,
            };
            observe(&request, None, None)
                .err()
                .map(|refusal| refusal.to_string())
        };
        for name in &projects[..6] {
            let refused = refusal(&id(name)).unwrap_or_else(|| panic!("{name} was planned"));
            assert!(
                refused.contains("Корень вне доступной области"),
                "{name}: {refused}"
            );
        }
        let unknown = refusal("unknown").unwrap();
        assert!(unknown.contains("нет подтверждённого корня"), "{unknown}");

        let snapshot = Snapshot::load(&report, "scan-1").unwrap();
        for name in &projects[6..] {
            let project = snapshot.project(&id(name)).unwrap();
            assert!(snapshot.check_structure(project, &home).is_ok(), "{name}");
            let guarded = snapshot
                .check_bounds(project, &home)
                .unwrap_err()
                .to_string();
            assert!(
                guarded.contains("связи с Docker или защищённые данные"),
                "{guarded}"
            );
        }
        assert!(Snapshot::load(&report, "scan-2").is_err());
    }
}
