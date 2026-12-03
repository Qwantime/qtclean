use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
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
    Npm,
    Cargo,
}

impl std::str::FromStr for CleanupKind {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "cargo" => Ok(Self::Cargo),
            "npm" => Ok(Self::Npm),
            _ => Err("ожидается cargo или npm"),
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
        let mut key = rule.as_bytes().to_vec();
        if let Some(p) = path {
            key.push(0);
            key.extend(p.as_os_str().as_encoded_bytes());
        }
        Self {
            id: digest(&key),
            rule: rule.into(),
            title: title.into(),
            group,
            verdict,
            path: path.map(Path::to_owned),
            bytes: None,
            partial: false,
            evidence,
            cleanup: None,
        }
    }
    pub fn instance(mut self, key: &str) -> Self {
        self.id = digest(format!("{}:{key}", self.rule).as_bytes());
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
    pub fn location(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn measurable_at(&self, home: &Path, roots: &[PathBuf]) -> Option<&Path> {
        self.location().filter(|p| {
            (self.group != Group::Worktrees && p.starts_with(home))
                || roots.iter().any(|r| p.starts_with(r))
        })
    }
    pub fn by_size(a: &Self, b: &Self) -> std::cmp::Ordering {
        b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id))
    }
}

#[derive(Serialize)]
pub struct Report {
    schema: u8,
    revision: String,
    scan_id: String,
    scanned_at: u64,
    quick: bool,
    roots: Vec<PathBuf>,
    findings: Vec<Finding>,
    warnings: Vec<String>,
}
impl Report {
    pub fn finish(
        revision: String,
        quick: bool,
        roots: Vec<PathBuf>,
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
            findings,
            warnings,
        }
    }
}
