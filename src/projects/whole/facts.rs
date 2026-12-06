//! One look at everything the removal depends on: the inventory, the disk, Git, Docker, the
//! archive and the open files. Composing the plan from these facts needs no further look.
use super::{
    Request,
    git::{self, Git},
};
use crate::{
    cleanup::metadata_stamp,
    disk,
    docker::compose::{self, Estate, Seen},
    host::Activity,
    model::{Group, Verdict},
    owner::{self, Parting},
    scope::{Row, Snapshot},
    vault::{self, Readiness},
    worktrees::{self, Linked},
};
use std::{
    collections::BTreeMap,
    io,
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
    pub excluded: BTreeMap<PathBuf, Option<u64>>,
    pub docker: Docker,
    /// Linked Git checkouts outside the root.
    pub worktrees: Vec<Linked>,
    pub leftovers: Vec<Parting>,
    pub sessions: Vec<Parting>,
    /// A process has files open in the root.
    pub busy: bool,
    /// Another project whose manifest names a path inside the root.
    pub dependant: Option<PathBuf>,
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

pub(super) fn observe(request: &Request) -> io::Result<Facts> {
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
            logs.insert(path.to_owned(), row.bytes);
        } else if restorable(row, path, root) {
            excluded.insert(path.to_owned(), row.bytes);
        }
    }
    let paths: Vec<PathBuf> = logs.keys().cloned().collect();
    let (mut leftovers, mut sessions) = owner::parting(&snapshot, root, request.home, &paths)?;
    for log in &mut sessions {
        log.bytes = logs.get(&log.path).copied().flatten();
    }
    sessions.extend(shared.into_iter().map(|(path, bytes)| Parting {
        path,
        bytes,
        token: None,
        reason: Some("Журнал связан и с другим проектом.".into()),
    }));
    // What the removal itself stands on must outlive it: the archive, and the app's folder
    // with the inventory.
    let archive = vault::readiness(request.config);
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut own = vec![real(request.config), real(request.report)];
    own.extend(archive.repo.as_deref().map(|repo| real(Path::new(repo))));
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
    let git = root.join(".git");
    let bare = ["objects", "refs"]
        .iter()
        .all(|dir| root.join(dir).is_dir());
    let own_repository =
        (disk::physical(&git) && git.is_dir()) || (bare && root.join("HEAD").is_file());
    let worktrees = if own_repository {
        let linked = worktrees::linked(root, snapshot.roots(), &activity);
        let mut linked = linked.map_err(context("Git не перечислил рабочие копии"))?;
        linked.retain(|checkout| !checkout.path.starts_with(root));
        linked
    } else {
        vec![]
    };
    let dependant = snapshot.dependant(root);
    let dependant = dependant.map_err(context("Зависимости других проектов не проверены"))?;
    let archive_inside = own.iter().any(|kept| kept.starts_with(root));
    let measured = disk::measure_group(root, &[root]);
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
        dependant: dependant.map(Path::to_owned),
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
            observe(&request).err().map(|refusal| refusal.to_string())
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
