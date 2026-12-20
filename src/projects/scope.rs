//! The saved graph defines the owner's selection. Live evidence may narrow that scope.
use crate::{
    cleanup::metadata_stamp,
    disk,
    model::{Finding, Group, Limit, Sources, Ticket, Verdict, digest, now},
    projects::libraries::{self, Evidence},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

/// Which project of which inventory, and where the archive is set up: what an operation on one
/// project is asked with.
pub struct Request<'a> {
    pub report: &'a Path,
    pub scan: &'a str,
    pub project: &'a str,
    /// The app's folder: the archive keeps its settings there in `vault.json`.
    pub config: &'a Path,
    pub home: &'a Path,
}

/// Why what lies in a root the inventory does not offer stays, whatever lock is lifted.
pub(crate) fn not_theirs(root: &Path) -> String {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    format!("Внутри отдельный репозиторий {name}: он не входит в этот проект.")
}

/// A root a project's look may open: a physical folder inside a scanned root, at least two
/// levels under the home folder and not under a preserved name. The inventory offers no
/// project whose root is not.
pub(crate) fn placed(root: &Path, home: &Path, roots: &[PathBuf]) -> bool {
    disk::physical(root)
        && !disk::preserved(root)
        && root
            .parent()
            .is_some_and(|parent| parent != home && parent.starts_with(home))
        && roots.iter().any(|r| root.starts_with(r))
}

#[derive(Deserialize)]
pub(crate) struct Snapshot {
    schema: u8,
    pub(crate) scan_id: String,
    /// Computed from the file itself when it is loaded, never read from it.
    #[serde(skip)]
    pub(crate) shape: String,
    roots: Vec<PathBuf>,
    #[serde(default)]
    manifests: Vec<PathBuf>,
    /// Absent in an inventory made before the scan listed the manifests of every kind.
    #[serde(default)]
    sources: Option<Sources>,
    projects: Vec<Project>,
    /// The roots of projects the scan found and does not offer: projects all the same to every
    /// guard of a removal. Absent in reports saved before they were kept.
    #[serde(default)]
    unlisted: Vec<PathBuf>,
    findings: Vec<Row>,
}
#[derive(Deserialize)]
pub(crate) struct Project {
    pub(crate) id: String,
    pub(crate) path: PathBuf,
    links: Vec<Link>,
}
#[derive(Deserialize)]
struct Link {
    finding_id: String,
    relation: String,
}
#[derive(Deserialize)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) rule: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) action: Option<Ticket>,
    pub(crate) verdict: Verdict,
    pub(crate) group: Option<Group>,
    pub(crate) bytes: Option<u64>,
    /// The size is a lower bound: the walk did not reach everything.
    #[serde(default)]
    pub(crate) partial: bool,
    #[serde(default)]
    pub(crate) title: Option<String>,
}
impl Snapshot {
    pub(super) fn sources(&self) -> io::Result<(Sources, Vec<PathBuf>)> {
        crate::discovery::project_sources(&self.roots)
    }
    fn row(&self, id: &str) -> Option<&Row> {
        self.findings.iter().find(|f| f.id == id)
    }
    fn candidates_in<'a>(&'a self, p: &'a Project) -> impl Iterator<Item = &'a Row> {
        self.findings
            .iter()
            .filter(|r| r.action.is_some() && self.contains(p, &r.id))
    }
    /// The project may be looked at: see `placed`.
    pub(super) fn placed(&self, p: &Project, home: &Path) -> bool {
        placed(&p.path, home, &self.roots)
    }
    /// The root the inventory does not offer that holds `path`, or is it: what lies there is
    /// that repository's, not the project's around it.
    pub(super) fn unlisted_above(&self, path: &Path) -> Option<&Path> {
        let roots = self.unlisted.iter().map(PathBuf::as_path);
        roots.filter(|root| path.starts_with(root)).max()
    }
    /// The roots of every project the scan found: those the inventory offers and those it does
    /// not, which stand in the way of a removal all the same.
    fn project_roots(&self) -> impl Iterator<Item = &Path> + Clone {
        let offered = self.projects.iter().map(|project| project.path.as_path());
        offered.chain(self.unlisted.iter().map(PathBuf::as_path))
    }
    /// Another project the scan found lies inside the root.
    pub(super) fn holds_projects(&self, p: &Project) -> bool {
        let mut others = self.project_roots().filter(|root| *root != p.path);
        others.any(|root| root.starts_with(&p.path))
    }
    /// The roots of the other projects of the inventory that lie inside this one's root and are
    /// still there, the outermost only: one inside another is part of it.
    pub(super) fn nested(&self, p: &Project) -> Vec<PathBuf> {
        let others = self.projects.iter().filter(|other| other.id != p.id);
        let inside = others.map(|other| other.path.as_path());
        let inside: Vec<&Path> = inside
            .filter(|path| *path != p.path && path.starts_with(&p.path) && path.is_dir())
            .collect();
        let outer = |path: &&&Path| !inside.iter().any(|o| o != *path && path.starts_with(o));
        inside
            .iter()
            .filter(outer)
            .map(|path| path.to_path_buf())
            .collect()
    }
    /// The roots of the other projects the scan found.
    pub(super) fn others(&self, p: &Project) -> Vec<PathBuf> {
        let others = self.project_roots().filter(|root| *root != p.path);
        others.map(Path::to_owned).collect()
    }
    /// The root is a physical folder of its own: inside a scanned root, at least two levels
    /// under the home folder, not under a preserved name and without another project in it.
    pub(super) fn check_structure(&self, p: &Project, home: &Path) -> io::Result<()> {
        if !self.placed(p, home) || self.holds_projects(p) {
            return Err(io::Error::other(
                "Корень вне доступной области или содержит другой проект.",
            ));
        }
        Ok(())
    }
    /// The structure, and no data that a plain move to the Trash would put at risk.
    pub(super) fn check_bounds(&self, p: &Project, home: &Path) -> io::Result<()> {
        self.check_structure(p, home)?;
        let root = &p.path;
        for row in self.findings.iter().filter(|f| self.contains(p, &f.id)) {
            if matches!(
                row.rule.as_str(),
                "docker-container"
                    | "docker-volume"
                    | "runtime-backups"
                    | "backups"
                    | "recovery"
                    | "migration-private"
            ) || row
                .path
                .as_ref()
                .is_some_and(|path| path.starts_with(root) && disk::preserved(path))
            {
                return Err(io::Error::other(
                    "В проекте есть связи с Docker или защищённые данные. Доступен точечный разбор.",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn load(file: &Path, scan: &str) -> io::Result<Self> {
        let raw: serde_json::Value =
            serde_json::from_slice(&disk::small_file(file, 64 * 1024 * 1024)?)?;
        let shape = crate::model::shape(&raw);
        let mut s: Self = serde_json::from_value(raw)?;
        if s.schema != 1 || s.scan_id != scan {
            return Err(io::Error::other("Отчёт сменился. Повторите действие."));
        }
        s.shape = shape;
        Ok(s)
    }
    /// The ids of every finding of the inventory.
    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> + Clone {
        self.findings.iter().map(|row| row.id.as_str())
    }
    /// The places of the findings that `takes` takes, in the inventory's order.
    pub(crate) fn found(&self, takes: impl Fn(&Row) -> bool) -> impl Iterator<Item = &Path> {
        let taken = self.findings.iter().filter(move |row| takes(row));
        taken.filter_map(|row| row.path.as_deref())
    }
    /// The findings at exactly this place.
    pub(crate) fn found_at(&self, path: &Path) -> impl Iterator<Item = &Row> {
        let at = |row: &&Row| row.path.as_deref() == Some(path);
        self.findings.iter().filter(at)
    }
    /// A finding names this place or something inside it.
    pub(crate) fn names_within(&self, path: &Path) -> bool {
        self.located().any(|(_, at)| at.starts_with(path))
    }
    /// The places of the linked checkouts the inventory found that are not this project's.
    pub(crate) fn foreign_checkouts(&self, p: &Project) -> impl Iterator<Item = PathBuf> {
        let foreign = |row: &&Row| row.rule == "git-worktree" && !self.contains(p, &row.id);
        self.findings
            .iter()
            .filter(foreign)
            .filter_map(|row| row.path.clone())
    }
    pub(crate) fn project(&self, id: &str) -> io::Result<&Project> {
        self.projects
            .iter()
            .find(|p| p.id == id && p.id == digest(p.path.as_os_str().as_encoded_bytes()))
            .ok_or_else(|| io::Error::other("У проекта нет подтверждённого корня в отчёте."))
    }
    fn owners(&self, finding: &str) -> Vec<&Project> {
        self.projects
            .iter()
            .filter(|p| p.links.iter().any(|l| l.finding_id == finding))
            .collect()
    }
    pub(crate) fn contains(&self, p: &Project, id: &str) -> bool {
        p.links.iter().any(|l| l.finding_id == id)
    }
    /// Findings linked to the project, each with the relation of its link.
    pub(super) fn linked<'a>(&'a self, p: &'a Project) -> impl Iterator<Item = (&'a Row, &'a str)> {
        let row = |l: &'a Link| Some((self.row(&l.finding_id)?, l.relation.as_str()));
        p.links.iter().filter_map(row)
    }
    /// Another project is linked to the finding too.
    pub(super) fn shared(&self, row: &Row) -> bool {
        self.owners(&row.id).len() > 1
    }
    /// The size the inventory measured for a finding.
    pub(super) fn measured(&self, id: &str) -> Option<u64> {
        self.row(id)?.bytes
    }
    pub(super) fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
    /// A project the scan found, other than `except`, whose folder lies inside `folder`.
    pub(super) fn project_inside(&self, folder: &Path, except: &Path) -> Option<&Path> {
        self.project_roots()
            .filter(|path| *path != folder && *path != except)
            .find(|path| path.starts_with(folder))
    }
    /// What the manifests of other projects say of `root`, its own checkouts `own` none of
    /// them, and where the list of them the scan made falls short. An inventory made before that list existed has its manifest folders
    /// and project roots read for the manifests in them instead.
    pub(super) fn dependants(&self, root: &Path, own: &[PathBuf]) -> (Evidence, Vec<Limit>) {
        if let Some(sources) = &self.sources {
            let files = sources.files.iter().map(PathBuf::as_path);
            return (libraries::evidence(files, root, own), sources.limits());
        }
        let folders = self.manifests.iter().chain(&self.unlisted);
        let folders: BTreeSet<_> = folders
            .chain(self.projects.iter().map(|p| &p.path))
            .collect();
        let files: Vec<PathBuf> = folders
            .into_iter()
            .flat_map(|dir| crate::discovery::sources_of(dir))
            .collect();
        let files = files.iter().map(PathBuf::as_path);
        (libraries::evidence(files, root, own), vec![Limit::Older])
    }
    fn located(&self) -> impl Iterator<Item = (&Row, &Path)> {
        self.findings
            .iter()
            .filter_map(|f| Some((f, f.path.as_deref()?)))
    }
    /// The inventory names this path, or it lies inside a named folder or a single project.
    /// A row that only groups other projects, or lies outside the scanned roots, covers nothing:
    /// a session started in a parent folder must not open that whole folder.
    pub(super) fn covers(&self, path: &Path) -> bool {
        let roots = self.project_roots();
        self.located().any(|(_, at)| path.starts_with(at))
            || roots.clone().any(|p| {
                path.starts_with(p)
                    && self.roots.iter().any(|root| p.starts_with(root))
                    && !roots
                        .clone()
                        .any(|other| other != p && other.starts_with(p))
            })
    }
    /// The root of a project the scan found.
    pub(super) fn project_root(&self, path: &Path) -> bool {
        self.project_roots().any(|root| root == path)
    }
    /// A finding names this path or a folder around it: a rule recognized what it is.
    pub(super) fn catalogued(&self, path: &Path) -> bool {
        self.located().any(|(_, at)| path.starts_with(at))
    }
    /// A registered Git checkout at or below the path.
    pub(super) fn worktree_within(&self, path: &Path) -> Option<&Path> {
        self.located()
            .find(|(f, at)| f.rule == "git-worktree" && at.starts_with(path))
            .map(|(_, at)| at)
    }
    /// The root of a project the scan found at or below the path.
    pub(super) fn project_within(&self, path: &Path) -> Option<&Path> {
        self.project_roots().find(|root| root.starts_with(path))
    }
    /// The root of a project the scan found strictly below the path.
    pub(super) fn project_below(&self, path: &Path) -> Option<&Path> {
        self.project_roots()
            .filter(|root| *root != path && root.starts_with(path))
            .min()
    }
    /// Protected data at, above or below the path.
    pub(crate) fn protects(&self, path: &Path) -> bool {
        self.located().any(|(f, at)| {
            f.verdict == Verdict::Protected && (path.starts_with(at) || at.starts_with(path))
        })
    }
    /// Projects linked to the deepest finding around the path, when there are several.
    pub(super) fn sharers(&self, path: &Path) -> Vec<&Path> {
        let nearest = self
            .located()
            .filter(|(_, at)| path.starts_with(at))
            .max_by_key(|(_, at)| at.components().count());
        let owners = nearest.map_or(vec![], |(f, _)| self.owners(&f.id));
        if owners.len() < 2 {
            return vec![];
        }
        owners.iter().map(|p| p.path.as_path()).collect()
    }
    fn directory_owner(&self, path: &Path) -> Option<&Project> {
        self.projects
            .iter()
            .filter(|p| path.starts_with(&p.path))
            .max_by_key(|p| p.path.components().count())
    }
    fn fingerprint(&self, project: &Project, saved: &Row, live: &Finding) -> Option<String> {
        let id = live.id();
        let ticket = saved.action.as_ref()?;
        if saved.id != id
            || !live.authorizes(ticket)
            || !disk::physical(&project.path)
            || self.owners(id).as_slice().first()?.id != project.id
            || self.owners(id).len() != 1
            || !project.links.iter().any(|l| {
                l.finding_id == id && matches!(l.relation.as_str(), "compose" | "compose_label")
            })
        {
            return None;
        }
        let mut origins = BTreeSet::new();
        let mut bindings = BTreeSet::new();
        let mut foreign = false;
        live.visit_origins(|origin| {
            bindings.insert(origin.clone());
            if !disk::physical(&origin.directory)
                || self
                    .directory_owner(&origin.directory)
                    .is_none_or(|p| p.id != project.id)
            {
                foreign = true;
            }
            if origin.relation == "compose_label" {
                origins.insert(origin.directory.clone());
            }
        });
        if foreign || origins.len() != 1 {
            return None;
        }
        let directory = origins.first()?;
        Some(digest(
            &serde_json::to_vec(&(
                &self.scan_id,
                &project.id,
                id,
                ticket,
                directory,
                bindings,
                metadata_stamp(directory).ok()?,
            ))
            .ok()?,
        ))
    }
}
#[derive(Serialize)]
pub struct DockerProof {
    id: String,
    fingerprint: String,
}
#[derive(Serialize)]
pub struct DockerReview {
    candidates: Vec<DockerProof>,
    resources: Vec<Resource>,
    warning: Option<String>,
}
#[derive(Serialize)]
struct Resource {
    name: String,
    kind: String,
    owners: BTreeSet<PathBuf>,
    evidence: Vec<String>,
}
pub fn docker_candidates(file: &Path, scan: &str, project: &str) -> io::Result<DockerReview> {
    let snapshot = Snapshot::load(file, scan)?;
    let p = snapshot.project(project)?;
    let (rows, warning) = crate::docker::inventory(true)?;
    let mut resources = Vec::new();
    for row in &rows {
        let mut owners = BTreeSet::new();
        row.visit_origins(|o| {
            if let Some(owner) = snapshot.directory_owner(&o.directory) {
                owners.insert(owner.path.clone());
            }
        });
        if owners.contains(&p.path) {
            resources.push(Resource {
                name: row.title().into(),
                kind: row.rule().into(),
                owners,
                evidence: row.evidence().iter().take(8).cloned().collect(),
            });
        }
    }
    let mut proofs = Vec::new();
    for saved in snapshot.candidates_in(p) {
        if let Some(proof) = rows
            .iter()
            .find(|f| f.id() == saved.id)
            .and_then(|f| snapshot.fingerprint(p, saved, f))
        {
            proofs.push(DockerProof {
                id: saved.id.clone(),
                fingerprint: proof,
            });
        }
    }
    Ok(DockerReview {
        candidates: proofs,
        resources,
        warning,
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockerPermit {
    pub model: String,
    pub decision: String,
    pub checked_at: u64,
    pub scan: String,
    pub project: String,
    pub id: String,
    pub fingerprint: String,
}
impl DockerPermit {
    fn valid(&self, current: u64, scan: &str, project: &str, id: &str, fingerprint: &str) -> bool {
        // The record names whichever agent model reviewed the object. The live check in
        // remove_docker is what authorizes the removal.
        !self.model.trim().is_empty()
            && self.decision == "allow"
            && self.scan == scan
            && self.project == project
            && self.id == id
            && self.checked_at <= current
            && current - self.checked_at <= 1800
            && self.fingerprint == fingerprint
    }
}
pub fn remove_docker(
    file: &Path,
    scan: &str,
    project: &str,
    ticket: &Ticket,
    permit: &DockerPermit,
) -> io::Result<()> {
    let no = || {
        io::Error::other("Решение агента или связи Docker изменились. Повторите проверку проекта.")
    };
    if !permit.valid(now(), scan, project, &permit.id, &permit.fingerprint) {
        return Err(no());
    }
    let s = Snapshot::load(file, scan)?;
    let p = s.project(project)?;
    let saved = s
        .row(&permit.id)
        .filter(|f| f.action.as_ref() == Some(ticket))
        .ok_or_else(no)?;
    // Ask the bundled provider with fresh evidence. A caller-supplied allow field alone
    // can never authorize a Docker mutation, including from the command line.
    let (current, _) = crate::docker::inventory(true)?;
    let live = current
        .iter()
        .find(|row| row.id() == saved.id)
        .ok_or_else(no)?;
    let fingerprint = s.fingerprint(p, saved, live).ok_or_else(no)?;
    if !permit.valid(now(), scan, project, &saved.id, &fingerprint) {
        return Err(no());
    }
    check_with_sol(&fingerprint, p, live)?;
    crate::docker::remove(ticket, |rows| {
        let fingerprint = rows
            .iter()
            .find(|f| f.id() == saved.id)
            .and_then(|live| s.fingerprint(p, saved, live))
            .ok_or_else(no)?;
        if !permit.valid(now(), scan, project, &saved.id, &fingerprint) {
            return Err(no());
        }
        Ok(())
    })
}

fn check_with_sol(fingerprint: &str, project: &Project, live: &Finding) -> io::Result<()> {
    let binary = std::env::current_exe()?.with_file_name("QtClean");
    if !binary.is_file() {
        return Err(io::Error::other(
            "Проверка агентом доступна в установленном QtClean для macOS.",
        ));
    }
    let data = serde_json::json!({"fingerprint":fingerprint, "project":project.path, "name":live.title(),"facts":live.evidence()});
    let reply = crate::host::command(
        binary
            .to_str()
            .ok_or_else(|| io::Error::other("Недоступен клиент агента"))?,
        &["--verify-docker-operation", &data.to_string()],
        None,
        135,
        4096,
    )?
    .output()?;
    #[derive(Deserialize)]
    struct Decision {
        id: String,
        action: String,
    }
    let decision: Decision = serde_json::from_slice(&reply)?;
    if decision.id != fingerprint || decision.action != "execute" {
        return Err(io::Error::other(
            "Агент сохранил объект Docker после заключительной проверки.",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalAuthorization {
    report: PathBuf,
    scan: String,
    project: String,
    parent: String,
}
impl LocalAuthorization {
    pub fn validate(&self, root: &Path, target: &Path) -> io::Result<()> {
        let snapshot = Snapshot::load(&self.report, &self.scan)?;
        snapshot.validate_path(&self.project, &self.parent, root, target)
    }
}
impl Snapshot {
    fn validate_path(
        &self,
        project: &str,
        parent: &str,
        root: &Path,
        target: &Path,
    ) -> io::Result<()> {
        let p = self.project(project)?;
        let denied =
            || io::Error::other("Связи объекта с проектами изменились. Обновите проверку.");
        if !disk::physical(root) || !disk::physical(target) || !target.starts_with(root) {
            return Err(denied());
        }
        if let Some(saved) = self.row(parent) {
            let owners = self.owners(&saved.id);
            if saved.path.as_deref() != Some(root) || owners.len() != 1 || owners[0].id != p.id {
                return Err(denied());
            }
        } else if self.directory_owner(root).is_none_or(|o| o.id != p.id) {
            return Err(denied());
        }
        if let Some(theirs) = self
            .unlisted_above(target)
            .filter(|root| root.starts_with(&p.path))
        {
            return Err(io::Error::other(not_theirs(theirs)));
        }
        if self.directory_owner(target).is_some_and(|o| o.id != p.id) {
            return Err(denied());
        }
        let sources: BTreeSet<_> = self
            .manifests
            .iter()
            .chain(self.projects.iter().map(|p| &p.path))
            .collect();
        for dir in sources {
            if !dir.is_dir() || self.directory_owner(dir).is_some_and(|o| o.id == p.id) {
                continue;
            }
            // Only what a parsed manifest proves stops a cleanup: what it guards can be rebuilt,
            // and there is no place for a caution of what a text only suggests.
            let proven = libraries::proven(dir)?;
            if proven
                .iter()
                .any(|path| path.starts_with(target) || target.starts_with(path))
            {
                return Err(io::Error::other(format!(
                    "Объект нужен локальной зависимости из {}",
                    dir.display()
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Group, Object, Verdict};
    use serde_json::json;
    #[test]
    fn permit_binds_live_owner_ticket_time_and_scan() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let other = root.join("second");
        std::fs::create_dir(&other).unwrap();
        let t = Ticket::new(
            Object::DockerImage {
                daemon: "local".into(),
                id: "image1".into(),
            },
            1,
        );
        let image = || {
            Finding::new(
                "docker-image",
                "preview",
                Group::Docker,
                Verdict::Review,
                None,
                vec![],
            )
            .with_ticket(t.clone())
        };
        let id = image().id().to_owned();
        let owner = digest(root.as_os_str().as_encoded_bytes());
        let data = json!({"schema":1,"scan_id":"s","roots":[root],"projects":[{"id":owner,"path":root,"links":[{"finding_id":id,"relation":"compose_label"}]},{"id":"second","path":other,"links":[]}],"findings":[{"id":id,"rule":"docker-image","action":t,"verdict":"review"}]});
        let s: Snapshot = serde_json::from_value(data.clone()).unwrap();
        let p = s.project(&owner).unwrap();
        let row = &s.findings[0];
        assert!(s.fingerprint(p, row, &image()).is_none());
        let live = || image().with_origin(&root, "compose_label");
        let fingerprint = s.fingerprint(p, row, &live()).unwrap();
        let permit = DockerPermit {
            model: "opus".into(),
            decision: "allow".into(),
            checked_at: 100,
            scan: "s".into(),
            project: owner.clone(),
            id: id.clone(),
            fingerprint: fingerprint.clone(),
        };
        assert!(permit.valid(110, "s", &owner, &id, &fingerprint));
        assert!(!permit.valid(1901, "s", &owner, &id, &fingerprint));
        assert!(!permit.valid(99, "s", &owner, &id, &fingerprint));
        assert!(!permit.valid(110, "other", &owner, &id, &fingerprint));
        assert!(!permit.valid(110, "s", &owner, &id, "changed"));
        assert!(
            s.fingerprint(p, row, &live().with_origin(&other, "compose_label"))
                .is_none()
        );
        let changed = live().with_ticket(Ticket::new(
            Object::DockerImage {
                daemon: "different".into(),
                id: "image1".into(),
            },
            1,
        ));
        assert!(s.fingerprint(p, row, &changed).is_none());
        let mut shared = data;
        shared["projects"][1]["links"] = json!([{"finding_id":id,"relation":"bind"}]);
        let multi: Snapshot = serde_json::from_value(shared).unwrap();
        assert!(
            multi
                .fingerprint(&multi.projects[0], &multi.findings[0], &live())
                .is_none()
        );
        assert!(crate::apply_object(&t).is_err());
        let unnamed = DockerPermit {
            model: " ".into(),
            ..permit
        };
        assert!(!unnamed.valid(110, "s", &owner, &id, &fingerprint));
    }

    /// A root the inventory found and does not offer, such as a repository in a folder whose
    /// name the engine keeps, is another project to every guard: the folder that holds it is
    /// no project of its own, what holds it is that project's place, and what lies in it is
    /// not this project's to clean. A report saved before such roots were kept still loads.
    #[test]
    fn a_root_the_inventory_does_not_offer_is_another_project_to_every_guard() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let (tools, legacy) = (
            base.join("Work/tools"),
            base.join("Work/tools/Backups/legacy"),
        );
        let inner = legacy.join("node_modules");
        std::fs::create_dir_all(&inner).unwrap();
        let id = digest(tools.as_os_str().as_encoded_bytes());
        let data = json!({"schema": 1, "scan_id": "s", "roots": [base.join("Work")],
            "findings": [], "projects": [{"id": id, "path": tools, "links": []}]});
        let old: Snapshot = serde_json::from_value(data.clone()).unwrap();
        assert!(!old.holds_projects(old.project(&id).unwrap()));
        let mut kept = data;
        kept["unlisted"] = json!([legacy]);
        let s: Snapshot = serde_json::from_value(kept).unwrap();
        let p = s.project(&id).unwrap();
        assert!(s.holds_projects(p));
        assert_eq!(s.others(p), std::slice::from_ref(&legacy));
        let backups = tools.join("Backups");
        assert_eq!(s.project_within(&backups), Some(legacy.as_path()));
        assert_eq!(s.project_below(&backups), Some(legacy.as_path()));
        assert_eq!(s.project_inside(&backups, &tools), Some(legacy.as_path()));
        assert!(s.project_root(&legacy));
        assert!(!s.covers(&tools.join("src")) && s.covers(&inner));
        let denied = s.validate_path(&id, "none", &tools, &inner).unwrap_err();
        let theirs = "Внутри отдельный репозиторий legacy: он не входит в этот проект.";
        assert_eq!(denied.to_string(), theirs);
    }

    /// A neighbour's manifest that does not parse still guards a local dependency: it is read
    /// as text. One that cannot be read refuses, naming its folder.
    #[test]
    fn a_neighbour_s_broken_manifest_still_guards_what_it_names() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let (root, other) = (base.join("app"), base.join("other"));
        let target = root.join("lib");
        for dir in [&target, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let id = digest(root.as_os_str().as_encoded_bytes());
        let data = json!({"schema": 1, "scan_id": "s", "roots": [base], "findings": [],
            "projects": [{"id": id, "path": root, "links": []},
                {"id": "other", "path": other, "links": []}]});
        let s: Snapshot = serde_json::from_value(data).unwrap();
        let check = || s.validate_path(&id, "none", &root, &target);
        let manifest = other.join("package.json");
        std::fs::write(&manifest, r#"{"name": "other",}"#).unwrap();
        assert!(check().is_ok());
        std::fs::write(
            &manifest,
            r#"{"dependencies": {"lib": "file:../app/lib"},}"#,
        )
        .unwrap();
        let refused = check().unwrap_err().to_string();
        let named = format!("Объект нужен локальной зависимости из {}", other.display());
        assert_eq!(refused, named);
        #[cfg(unix)]
        // As root every file can be read: this part is skipped.
        if unsafe { libc::getuid() } != 0 {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&manifest, "{}").unwrap();
            std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o000)).unwrap();
            let refused = check().unwrap_err().to_string();
            std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o644)).unwrap();
            let unread = format!(
                "Манифест в {} не читается: ссылки из него не проверены.",
                other.display()
            );
            assert_eq!(refused, unread);
        }
    }
}
