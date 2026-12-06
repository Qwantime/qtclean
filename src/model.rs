use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Build,
    Packages,
    Docker,
    Worktrees,
    Workspace,
    Agents,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Rebuildable,
    Review,
    Protected,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CleanupKind {
    Dependency,
    Webpack,
    Npm,
    Cargo,
}

impl std::str::FromStr for CleanupKind {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "dependency" => Ok(Self::Dependency),
            "webpack" => Ok(Self::Webpack),
            "cargo" => Ok(Self::Cargo),
            "npm" => Ok(Self::Npm),
            _ => Err("ожидается cargo, npm или webpack"),
        }
    }
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Object {
    Worktree { main: PathBuf, path: PathBuf },
    DockerImage { daemon: String, id: String },
    DockerCache { daemon: String, id: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub object: Object,
    pub token: String,
}
impl Ticket {
    pub fn new(object: Object, facts: impl Serialize) -> Self {
        let token = digest(&serde_json::to_vec(&(&object, facts)).expect("serializable evidence"));
        Self { object, token }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origin {
    pub directory: PathBuf,
    pub relation: String,
}
impl Origin {
    pub fn new(directory: &Path, relation: &str) -> Self {
        Self {
            directory: directory.into(),
            relation: relation.into(),
        }
    }
}

fn path_id(rule: &str, path: Option<&Path>) -> String {
    let mut key = rule.as_bytes().to_vec();
    if let Some(p) = path {
        key.push(0);
        key.extend(p.as_os_str().as_encoded_bytes());
    }
    digest(&key)
}
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Link {
    finding_id: String,
    relation: String,
}
#[derive(Serialize)]
pub struct Project {
    id: String,
    path: PathBuf,
    links: BTreeSet<Link>,
    sessions: Vec<Session>,
}
impl Project {
    pub fn new(path: &Path) -> Self {
        Self {
            id: digest(path.as_os_str().as_encoded_bytes()),
            path: path.into(),
            links: BTreeSet::new(),
            sessions: vec![],
        }
    }
    pub fn link(&mut self, f: &Finding, relation: &str) {
        self.links.insert(Link {
            finding_id: f.id().into(),
            relation: relation.into(),
        });
    }
    pub fn add_session(&mut self, mut session: Session, log: Option<&Finding>) {
        if let Some(row) = log {
            self.link(row, "session_log");
            session.related.push(row.id().into());
        }
        for dir in session.cwd.ancestors() {
            let id = path_id("git-worktree", Some(dir));
            if self.links.contains(&Link {
                finding_id: id.clone(),
                relation: "worktree".into(),
            }) {
                session.related.push(id);
                break;
            }
        }
        self.sessions.push(session);
    }
}

#[derive(Serialize)]
pub struct Session {
    pub id: String,
    pub agent: &'static str,
    pub cwd: PathBuf,
    pub updated_at: i64,
    pub archived: bool,
    pub related: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct Finding {
    id: String,
    rule: String,
    title: String,
    group: Group,
    verdict: Verdict,
    path: Option<PathBuf>,
    bytes: Option<u64>,
    partial: bool,
    evidence: Vec<String>,
    cleanup: Option<CleanupKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assessment: Option<crate::timeline::Assessment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action: Option<Ticket>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    related: Vec<String>,
    #[serde(skip)]
    origins: Vec<Origin>,
}

impl Finding {
    pub fn new(
        rule: &str,
        title: &str,
        group: Group,
        verdict: Verdict,
        path: Option<&Path>,
        evidence: Vec<String>,
    ) -> Self {
        Self {
            id: path_id(rule, path),
            rule: rule.into(),
            title: title.into(),
            group,
            verdict,
            path: path.map(Path::to_owned),
            bytes: None,
            partial: false,
            assessment: crate::timeline::observed(rule, path, &evidence),
            evidence,
            cleanup: None,
            action: None,
            related: vec![],
            origins: vec![],
        }
    }
    pub fn instance(mut self, key: &str) -> Self {
        self.id = digest(format!("{}:{key}", self.rule).as_bytes());
        self
    }
    pub fn assessed(mut self, assessment: crate::timeline::Assessment) -> Self {
        self.assessment = Some(assessment);
        self
    }
    pub fn measured(mut self, bytes: u64, partial: bool) -> Self {
        self.bytes = Some(bytes);
        self.partial = partial;
        self
    }
    pub fn with_cleanup(mut self, kind: CleanupKind) -> Self {
        self.cleanup = Some(kind);
        self
    }
    pub(crate) fn title(&self) -> &str {
        &self.title
    }
    pub(crate) fn evidence(&self) -> &[String] {
        &self.evidence
    }
    pub(crate) fn rule(&self) -> &str {
        &self.rule
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn authorizes(&self, ticket: &Ticket) -> bool {
        self.action.as_ref() == Some(ticket)
    }
    pub fn connect(
        &mut self,
        related: impl IntoIterator<Item = String>,
        origins: impl IntoIterator<Item = Origin>,
    ) {
        self.related.extend(related);
        self.related.sort();
        self.related.dedup();
        self.origins.extend(origins);
        self.origins.sort();
        self.origins.dedup();
    }
    pub fn visit_origins(&self, visit: impl FnMut(&Origin)) {
        self.origins.iter().for_each(visit);
    }
    pub fn with_ticket(mut self, ticket: Ticket) -> Self {
        self.action = Some(ticket);
        self
    }
    pub fn with_origin(mut self, directory: &Path, relation: &str) -> Self {
        self.origins.push(Origin::new(directory, relation));
        self
    }
    pub fn location(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn measurable_at(&self, home: &Path, roots: &[PathBuf]) -> Option<&Path> {
        self.location().filter(|p| {
            self.rule != "local-library" && {
                (self.group != Group::Worktrees && p.starts_with(home))
                    || roots.iter().any(|r| p.starts_with(r))
            }
        })
    }
    pub fn by_size(a: &Self, b: &Self) -> std::cmp::Ordering {
        b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id))
    }
}

/// Bytes on the volume that holds the home folder; `free` is what the user may still write.
#[derive(Serialize)]
pub struct Volume {
    pub total: u64,
    pub free: u64,
}

#[derive(Serialize)]
pub struct Report {
    schema: u8,
    revision: String,
    scan_id: String,
    scanned_at: u64,
    quick: bool,
    roots: Vec<PathBuf>,
    manifests: Vec<PathBuf>,
    projects: Vec<Project>,
    findings: Vec<Finding>,
    warnings: Vec<String>,
    /// Absent in reports saved by older versions and where the system does not tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<Volume>,
}
impl Report {
    pub fn finish(
        revision: String,
        quick: bool,
        roots: Vec<PathBuf>,
        manifests: Vec<PathBuf>,
        projects: Vec<Project>,
        mut findings: Vec<Finding>,
        warnings: Vec<String>,
    ) -> Self {
        findings.sort_by(Finding::by_size);
        let moment = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let scanned_at = moment.as_secs();
        let scan_id = digest(
            &serde_json::to_vec(&(moment.as_nanos(), quick, &roots, &revision, &findings))
                .expect("serializable report"),
        );
        Self {
            schema: 1,
            revision,
            scan_id,
            scanned_at,
            quick,
            roots,
            manifests,
            projects,
            findings,
            warnings,
            volume: None,
        }
    }
    /// Attached once `scan_id` is settled, so the id never depends on the free space.
    pub fn with_volume(mut self, volume: Option<Volume>) -> Self {
        self.volume = volume;
        self
    }
}
