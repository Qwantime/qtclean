//! Docker's build cache as one row of the sweep: what a prune of the current context's own
//! builder would give back now. Docker is only asked, never started, and only through a local
//! socket; a home in which Docker was never set up is not asked at all. The look waits for the
//! answer at most a few seconds, so a slow Docker does not hold the board.
use super::{Cause, Denial, Group, Row, places::Kind};
use crate::host::command;
use serde_json::Value;
use std::{
    io,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) const TITLE: &str = "Кэш сборки Docker";
pub(super) const STOPPED: &str = "Docker не запущен: кэш сборки не измерен.";
pub(super) const LATE: &str = "Docker не ответил вовремя: кэш сборки не измерен.";

/// How a look asks Docker: the program, and how long the board waits for its answer.
#[derive(Clone, Debug)]
pub(crate) struct Probe {
    pub(crate) tool: String,
    pub(crate) limit: Duration,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            tool: "docker".into(),
            limit: Duration::from_secs(8),
        }
    }
}

/// What Docker said about its build cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cache {
    /// No Docker in this home, no `docker` program, or a context that is not a local socket.
    Absent,
    /// Docker did not answer, with the sentence; the context, when it could be read.
    Denied(&'static str, Option<String>),
    /// The current context's own builder: what a prune gives back, and the whole cache.
    Measured {
        context: String,
        reclaimable: u64,
        total: u64,
    },
}

/// An answer on its way.
pub(crate) struct Pending {
    answer: mpsc::Receiver<Cache>,
    until: Instant,
}
impl Probe {
    /// Asks in a thread of its own, beside the other groups.
    pub(crate) fn start(&self, home: &Path) -> Pending {
        let (send, answer) = mpsc::channel();
        let (tool, home) = (self.tool.clone(), home.to_path_buf());
        thread::spawn(move || {
            let _ = send.send(measure(&tool, &home));
        });
        Pending {
            answer,
            until: Instant::now() + self.limit,
        }
    }
}
impl Pending {
    /// The answer, or that Docker did not answer within the limit.
    pub(crate) fn wait(self) -> Cache {
        let left = self.until.saturating_duration_since(Instant::now());
        self.answer
            .recv_timeout(left)
            .unwrap_or(Cache::Denied(LATE, None))
    }
}

/// Asks the current context's own builder through `buildx`, as the Docker page does.
pub(crate) fn measure(tool: &str, home: &Path) -> Cache {
    if !home.join(".docker").is_dir() {
        return Cache::Absent;
    }
    let format = "{{.Name}}\n{{.Endpoints.docker.Host}}";
    let raw = match command(
        tool,
        &["context", "inspect", "--format", format],
        None,
        4,
        8192,
    )
    .and_then(|reply| reply.output())
    {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Cache::Absent,
        Err(_) => return Cache::Denied(STOPPED, None),
        Ok(raw) => raw,
    };
    let Ok((context, endpoint)) = crate::docker::parse_context(&String::from_utf8_lossy(&raw))
    else {
        return Cache::Absent;
    };
    let Some(socket) = endpoint.strip_prefix("unix://") else {
        return Cache::Absent;
    };
    if !crate::docker::plain_name(&context) {
        return Cache::Absent;
    }
    if !Path::new(socket).exists() {
        return Cache::Denied(STOPPED, Some(context));
    }
    let builder = buildx(tool, &context, &["inspect", &context], 8);
    match builder {
        Err(_) => return Cache::Denied(STOPPED, Some(context)),
        Ok(info) if !crate::docker::local_builder(&String::from_utf8_lossy(&info), &context) => {
            return Cache::Absent;
        }
        Ok(_) => {}
    }
    match du(tool, &context) {
        Ok(records) => Cache::Measured {
            reclaimable: reclaimable(&records),
            total: total(&records),
            context,
        },
        Err(_) => Cache::Denied(STOPPED, Some(context)),
    }
}
fn buildx(tool: &str, context: &str, args: &[&str], seconds: u64) -> io::Result<Vec<u8>> {
    let mut parts = vec!["--context", context, "buildx"];
    parts.extend(args);
    command(tool, &parts, None, seconds, 12 * 1024 * 1024)?.output()
}
fn du(tool: &str, context: &str) -> io::Result<Vec<Value>> {
    let args = ["du", "--builder", context, "--format", "json"];
    records(&buildx(tool, context, &args, 8)?)
}
/// The records `buildx du --format json` prints, one object after another.
pub(super) fn records(raw: &[u8]) -> io::Result<Vec<Value>> {
    serde_json::Deserializer::from_slice(raw)
        .into_iter()
        .collect::<Result<_, _>>()
        .map_err(io::Error::other)
}
/// What a prune without `--all` takes: records nothing uses, but not the builder's own
/// frontend and internal records.
pub(super) fn reclaimable(records: &[Value]) -> u64 {
    let free = |r: &Value| match r["Reclaimable"].as_bool() {
        Some(reclaimable) => reclaimable,
        None => r["InUse"] == false,
    };
    let own = |r: &Value| matches!(r["Type"].as_str(), Some("frontend" | "internal"));
    records
        .iter()
        .filter(|r| free(r) && !own(r))
        .filter_map(|r| bytes(&r["Size"]))
        .sum()
}
pub(super) fn total(records: &[Value]) -> u64 {
    records.iter().filter_map(|r| bytes(&r["Size"])).sum()
}
/// A size as a number, or in Docker's words: `512B`, `4.096kB`, `1.2GB`, powers of a thousand.
pub(super) fn bytes(said: &Value) -> Option<u64> {
    if let Some(bytes) = said.as_u64() {
        return Some(bytes);
    }
    let text = said.as_str()?.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (figure, unit) = text.split_at(split);
    let scale: f64 = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    let figure: f64 = figure.trim().parse().ok()?;
    Some((figure * scale).round() as u64)
}

/// The row's id: the kind and the context's name, the same in every look.
pub(crate) fn row_id(context: &str) -> String {
    let seed = serde_json::json!(["sweep-row-v1", Kind::Docker.id(), context]);
    crate::model::digest(seed.to_string().as_bytes())
}
/// The group as the board shows it; none at all without Docker.
pub(super) fn group(cache: &Cache) -> Option<Group> {
    match cache {
        Cache::Absent => None,
        Cache::Denied(said, _) => Some(Group::new(
            Kind::Docker,
            vec![],
            Some(Denial::new(Cause::Other, *said)),
        )),
        Cache::Measured {
            context,
            reclaimable,
            ..
        } => {
            let rows = (*reclaimable > 0)
                .then(|| Row::docker(row_id(context), TITLE.into(), *reclaimable))
                .into_iter()
                .collect();
            Some(Group::new(Kind::Docker, rows, None))
        }
    }
}

/// Prunes what nothing uses from the context's own builder: no `--all` and no filter, so
/// images, containers, volumes and the builder's own records stay. What went is the cache's
/// size before less after, or the command's own total when Docker stops answering after it.
pub(super) fn prune(tool: &str, context: &str) -> Result<u64, String> {
    let before = du(tool, context).map(|r| total(&r));
    let args = ["prune", "--builder", context, "--force"];
    let said = buildx(tool, context, &args, 600)
        .map_err(|e| format!("Docker не ответил: кэш сборки не очищен ({e})."))?;
    let after = du(tool, context).map(|r| total(&r));
    match (before, after) {
        (Ok(before), Ok(after)) => Ok(before.saturating_sub(after)),
        _ => Ok(said_total(&String::from_utf8_lossy(&said)).unwrap_or_default()),
    }
}
/// The `Total:` line `buildx prune` ends with.
fn said_total(said: &str) -> Option<u64> {
    let line = said
        .lines()
        .find_map(|line| line.trim().strip_prefix("Total:"))?;
    bytes(&Value::String(line.trim().to_owned()))
}
