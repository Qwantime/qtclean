pub(crate) mod compose;
mod objects;
mod summary;
use crate::{
    host::command,
    model::{Finding, Object, Ticket},
};
use serde_json::Value;
use std::{io, path::Path};

fn bad() -> io::Error {
    io::Error::other("Docker не подтвердил выбранный объект или локальный движок")
}
/// Docker Desktop removes its socket on quit. A stale socket refuses the connection.
fn stopped() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "Docker не запущен. Запустите Docker Desktop и повторите.",
    )
}
fn context() -> io::Result<(String, String)> {
    let raw = command(
        "docker",
        &[
            "context",
            "inspect",
            "--format",
            "{{.Name}}\n{{.Endpoints.docker.Host}}",
        ],
        None,
        4,
        8192,
    )?
    .output()?;
    parse_context(std::str::from_utf8(&raw).map_err(io::Error::other)?)
}
/// The current context's name and endpoint as `docker context inspect` prints them, when the
/// endpoint is a local socket or pipe: a context that needs a network is not asked.
pub(crate) fn parse_context(out: &str) -> io::Result<(String, String)> {
    let (name, endpoint) = out.trim().split_once('\n').ok_or_else(bad)?;
    if !endpoint.starts_with("unix:///") && !endpoint.starts_with("npipe:////./pipe/") {
        return Err(bad());
    }
    Ok((name.into(), endpoint.into()))
}
/// A context's name that can be passed as an argument: no option, no odd character.
pub(crate) fn plain_name(name: &str) -> bool {
    !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
/// The builder `docker buildx inspect` describes is the context's own Docker engine, running.
pub(crate) fn local_builder(info: &str, context: &str) -> bool {
    let values = |key: &str| -> Vec<&str> {
        info.lines()
            .filter_map(|line| {
                let (k, v) = line.split_once(':')?;
                (k == key).then(|| v.trim())
            })
            .collect()
    };
    values("Driver") == ["docker"]
        && values("Endpoint") == [context]
        && values("Status") == ["running"]
}
struct Engine {
    context: String,
    socket: String,
    identity: String,
}
impl Engine {
    fn connect() -> io::Result<Self> {
        let (name, endpoint) = context()?;
        let socket = endpoint
            .strip_prefix("unix://")
            .filter(|p| Path::new(p).is_absolute())
            .ok_or_else(bad)?;
        if !plain_name(&name) {
            return Err(bad());
        }
        if !Path::new(socket).exists() {
            return Err(stopped());
        }
        let mut engine = Self {
            context: name,
            socket: socket.into(),
            identity: String::new(),
        };
        // Only a refused connection means a stopped daemon. A timeout or a bad answer from a
        // busy engine must not switch the container check off.
        let reply = engine.raw("GET", "/info")?;
        if reply.code() == Some(7) {
            return Err(stopped());
        }
        let info: Value = serde_json::from_slice(&reply.output()?)?;
        let id = info["ID"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(bad)?;
        engine.identity = crate::model::digest(format!("{socket}\0{id}").as_bytes());
        Ok(engine)
    }
    fn request(&self, method: &str, path: &str) -> io::Result<Value> {
        Ok(serde_json::from_slice(&self.raw(method, path)?.output()?)?)
    }
    fn raw(&self, method: &str, path: &str) -> io::Result<crate::host::Reply> {
        let url = format!("http://localhost{path}");
        command(
            "curl",
            &[
                "--disable",
                "--noproxy",
                "*",
                "--silent",
                "--fail",
                "--max-time",
                "24",
                "--unix-socket",
                &self.socket,
                "--request",
                method,
                &url,
            ],
            None,
            26,
            32 * 1024 * 1024,
        )
    }
    fn usage(&self) -> io::Result<Value> {
        self.request("GET", "/system/df?verbose=1")
    }
    fn buildx(&self, args: &[&str]) -> io::Result<Vec<u8>> {
        let mut parts = vec!["--context", &self.context, "buildx"];
        parts.extend(args);
        command("docker", &parts, None, 28, 12 * 1024 * 1024)?.output()
    }
    fn builder(&self) -> io::Result<()> {
        let raw = self.buildx(&["inspect", &self.context])?;
        let info = std::str::from_utf8(&raw).map_err(io::Error::other)?;
        if local_builder(info, &self.context) {
            Ok(())
        } else {
            Err(bad())
        }
    }
    fn cache(&self, id: Option<&str>) -> io::Result<Vec<Value>> {
        let mut args = vec![
            "du",
            "--builder",
            &self.context,
            "--filter",
            "type=regular",
            "--format",
            "json",
        ];
        let filter = id.map(|id| format!("id={id}"));
        if let Some(f) = &filter {
            args.extend(["--filter", f]);
        }
        let raw = self.buildx(&args)?;
        serde_json::Deserializer::from_slice(&raw)
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(io::Error::other)
    }
}
pub fn inventory(detailed: bool) -> io::Result<(Vec<Finding>, Option<String>)> {
    let (_, endpoint) = context()?;
    if endpoint
        .strip_prefix("unix://")
        .is_some_and(|socket| !Path::new(socket).exists())
    {
        return Err(stopped());
    }
    if !detailed || endpoint.starts_with("npipe:") {
        return Ok((
            summary::read(&endpoint)?,
            detailed.then(|| "Детализация доступна для локального Unix-сокета.".into()),
        ));
    }
    let full = Engine::connect().and_then(|engine| {
        let data = engine.usage()?;
        Ok((engine, data))
    });
    let (engine, data) = match full {
        Ok(result) => result,
        Err(e) if e.kind() == io::ErrorKind::NotConnected => return Err(e),
        Err(e) => {
            return Ok((
                summary::read(&endpoint)?,
                Some(format!("Docker вернул только сводку ({e}).")),
            ));
        }
    };
    let (cache, warning) = match engine.builder().and_then(|()| engine.cache(None)) {
        Ok(items) => (items, None),
        Err(_) => (
            vec![],
            Some(
                "Buildx не подтвердил локальный сборщик. Записи кэша доступны для просмотра."
                    .into(),
            ),
        ),
    };
    Ok((
        objects::inventory(&data, &cache, &engine.identity, detailed)?,
        warning,
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum Reach {
    /// A regenerable object only has to stay clear of containers that can hold it open.
    /// Host process lists do not show file handles inside the Docker VM.
    Active,
    /// Unique data also belongs to stopped containers and to their Compose project.
    Declared,
}
#[derive(Debug, PartialEq)]
enum Holder {
    Container(String),
    Compose,
}
/// What the local engine knows about containers at one moment.
pub(crate) enum Containers {
    /// No Docker installation on this host.
    Absent,
    Stopped,
    Listed(Value),
}
/// The size the engine gives for each volume, where it gives one. Without a running engine
/// nothing is known.
pub(crate) fn volume_sizes() -> io::Result<std::collections::BTreeMap<String, Option<u64>>> {
    let Reached::Engine(engine) = reach()? else {
        return Ok(Default::default());
    };
    let usage = engine.usage()?;
    let volumes = usage["Volumes"].as_array().into_iter().flatten();
    // The engine says -1 for a size it has not measured.
    let sized = volumes.filter_map(|v| {
        Some((
            v["Name"].as_str()?.to_owned(),
            v["UsageData"]["Size"].as_u64(),
        ))
    });
    Ok(sized.collect())
}
/// The local engine, or why there is none to ask.
enum Reached {
    Absent,
    Stopped,
    Engine(Engine),
}
fn reach() -> io::Result<Reached> {
    if !std::env::home_dir().is_some_and(|h| h.join(".docker").is_dir())
        && !Path::new("/var/run/docker.sock").exists()
    {
        return Ok(Reached::Absent);
    }
    match Engine::connect() {
        Ok(engine) => Ok(Reached::Engine(engine)),
        Err(e) if e.kind() == io::ErrorKind::NotConnected => Ok(Reached::Stopped),
        // Docker settings without a client: there is no local engine to ask.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Reached::Absent),
        Err(e) => Err(e),
    }
}
impl Containers {
    pub(crate) fn observe() -> io::Result<Self> {
        Ok(match reach()? {
            Reached::Absent => Self::Absent,
            Reached::Stopped => Self::Stopped,
            Reached::Engine(engine) => {
                Self::Listed(engine.request("GET", "/containers/json?all=1")?)
            }
        })
    }
    fn holder(&self, paths: &[&Path], reach: Reach) -> io::Result<Option<Holder>> {
        match self {
            Self::Listed(list) => holder(list, paths, reach),
            Self::Stopped if reach == Reach::Declared => Err(stopped()),
            _ => Ok(None),
        }
    }
    /// A container that can hold the path open right now.
    pub(crate) fn running_on(&self, path: &Path) -> io::Result<Option<String>> {
        Ok(match self.holder(&[path], Reach::Active)? {
            Some(Holder::Container(name)) => Some(name),
            _ => None,
        })
    }
    /// A reason for the owner to look twice. It never blocks a recoverable move.
    /// A stopped daemon is one scan-level warning, not a mark on every object.
    pub(crate) fn caution(&self, path: &Path) -> Option<String> {
        let Self::Listed(list) = self else {
            return None;
        };
        match holder(list, &[path], Reach::Declared).ok()?? {
            Holder::Container(name) => Some(format!("Папка подключена к контейнеру {name}.")),
            Holder::Compose => Some("Папка относится к проекту Compose.".into()),
        }
    }
}
/// The whole project: every container and Compose registration counts, so the daemon must answer.
pub(crate) fn check_project(root: &Path) -> io::Result<()> {
    check_host(&[root], Reach::Declared)
}
/// Regenerable objects: a stopped daemon or a stopped container cannot be using them.
pub(crate) fn check_mounts(paths: &[&Path]) -> io::Result<()> {
    check_host(paths, Reach::Active)
}
fn check_host(paths: &[&Path], reach: Reach) -> io::Result<()> {
    Err(io::Error::other(
        match Containers::observe()?.holder(paths, reach)? {
            None => return Ok(()),
            Some(Holder::Compose) => "Корень связан с зарегистрированным проектом Compose.".into(),
            Some(Holder::Container(name)) if reach == Reach::Active => {
                format!("Папку держит работающий контейнер {name}. Остановите его и повторите.")
            }
            Some(Holder::Container(name)) => {
                format!("Папка подключена к контейнеру {name}. Сначала удалите контейнер.")
            }
        },
    ))
}
fn holder(containers: &Value, paths: &[&Path], reach: Reach) -> io::Result<Option<Holder>> {
    // The engine keeps the spelling Compose was started with: through a link or in another
    // letter case. The paths under check are canonical.
    let overlaps = |other: &Path| {
        let other = other.canonicalize().unwrap_or_else(|_| other.to_path_buf());
        paths
            .iter()
            .any(|p| other.starts_with(p) || p.starts_with(&other))
    };
    for c in containers.as_array().ok_or_else(bad)? {
        let state = c["State"].as_str().ok_or_else(bad)?;
        if reach == Reach::Active && !matches!(state, "running" | "paused" | "restarting") {
            continue;
        }
        if reach == Reach::Declared
            && let Some(cwd) = c["Labels"]["com.docker.compose.project.working_dir"].as_str()
            && overlaps(objects::host_path(cwd))
        {
            return Ok(Some(Holder::Compose));
        }
        for mount in c["Mounts"].as_array().ok_or_else(bad)? {
            if mount["Type"] == "bind"
                && overlaps(objects::host_path(
                    mount["Source"].as_str().ok_or_else(bad)?,
                ))
            {
                let name = c["Names"][0].as_str().unwrap_or_default();
                return Ok(Some(Holder::Container(name.trim_start_matches('/').into())));
            }
        }
    }
    Ok(None)
}

pub(crate) fn remove(
    ticket: &Ticket,
    check_scope: impl FnOnce(&[Finding]) -> io::Result<()>,
) -> io::Result<()> {
    let engine = Engine::connect()?;
    let data = engine.usage()?;
    // The ownership check and deletion share this daemon connection and usage snapshot.
    let cache = match &ticket.object {
        Object::DockerCache { id, .. } if objects::cache_id(id) => {
            engine.builder()?;
            engine.cache(Some(id))?
        }
        _ => Vec::new(),
    };
    check_scope(&objects::inventory(&data, &cache, &engine.identity, true)?)?;
    match &ticket.object {
        Object::DockerImage { daemon, id }
            if daemon == &engine.identity && objects::image_id(id) =>
        {
            let items = objects::items(&data, "ImageUsage", "Images")?;
            let row = items.iter().find(|x| x["Id"] == *id).ok_or_else(bad)?;
            let containers = objects::items(&data, "ContainerUsage", "Containers")?;
            if containers.iter().any(|c| c["ImageID"] == *id)
                || objects::image_ticket(row, daemon).as_ref() != Some(ticket)
            {
                return Err(bad());
            }
            engine.request("DELETE", &format!("/images/{id}?force=false&noprune=true"))?;
        }
        Object::DockerCache { daemon, id }
            if daemon == &engine.identity && objects::cache_id(id) =>
        {
            engine.builder()?;
            let live = engine.cache(Some(id))?;
            let row = objects::items(&data, "BuildCacheUsage", "BuildCache")?
                .iter()
                .find(|x| x["ID"] == *id)
                .ok_or_else(bad)?;
            if live.len() != 1
                || objects::cache_ticket(row, &live[0], daemon).as_ref() != Some(ticket)
            {
                return Err(bad());
            }
            let filter = format!("id={id}");
            engine.buildx(&[
                "prune",
                "--builder",
                &engine.context,
                "--filter",
                &filter,
                "--filter",
                "type=regular",
                "--force",
            ])?;
            if !engine.cache(Some(id))?.is_empty() {
                return Err(io::Error::other(
                    "BuildKit сохранил запись. Обновите проверку.",
                ));
            }
        }
        _ => return Err(bad()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn container(state: &str) -> Value {
        json!([{
            "Names": ["/atlas-web-1"],
            "State": state,
            "Labels": {"com.docker.compose.project.working_dir": "/Work/atlas"},
            "Mounts": [
                {"Type": "bind", "Source": "/Work/atlas"},
                {"Type": "volume", "Source": "/var/lib/docker/volumes/atlas_pg/_data"}
            ]
        }])
    }
    fn named() -> Option<Holder> {
        Some(Holder::Container("atlas-web-1".into()))
    }

    #[test]
    fn only_a_container_that_can_hold_files_blocks_a_regenerable_object() {
        let cache = Path::new("/Work/atlas/.next/cache/webpack/0.pack");
        for state in ["running", "paused", "restarting"] {
            let found = holder(&container(state), &[cache], Reach::Active).unwrap();
            assert_eq!(found, named());
        }
        for state in ["exited", "created", "dead"] {
            let found = holder(&container(state), &[cache], Reach::Active).unwrap();
            assert_eq!(found, None);
        }
        let elsewhere = Path::new("/Work/other/target");
        let found = holder(&container("running"), &[elsewhere], Reach::Active).unwrap();
        assert_eq!(found, None);
    }

    #[test]
    fn unique_data_also_belongs_to_stopped_containers_and_compose() {
        let root = Path::new("/Work/atlas");
        let mut stopped = container("exited");
        let found = holder(&stopped, &[root], Reach::Declared).unwrap();
        assert_eq!(found, Some(Holder::Compose));
        stopped[0]["Labels"] = json!({});
        assert_eq!(holder(&stopped, &[root], Reach::Declared).unwrap(), named());
        let other = Path::new("/Work/other");
        assert_eq!(holder(&stopped, &[other], Reach::Declared).unwrap(), None);
    }

    #[test]
    fn a_stopped_daemon_blocks_only_decisions_about_unique_data() {
        let path = Path::new("/Work/atlas/.runtime");
        assert_eq!(Containers::Stopped.running_on(path).unwrap(), None);
        assert!(
            Containers::Stopped
                .holder(&[path], Reach::Declared)
                .is_err()
        );
        assert_eq!(Containers::Stopped.caution(path), None);
        assert_eq!(Containers::Absent.caution(path), None);
        let live = Containers::Listed(container("exited"));
        assert_eq!(live.running_on(path).unwrap(), None);
        assert!(live.caution(path).unwrap().contains("Compose"));
    }

    #[test]
    fn an_incomplete_engine_answer_is_refused() {
        let cache = Path::new("/Work/atlas/target");
        assert!(holder(&json!({}), &[cache], Reach::Active).is_err());
        assert!(holder(&json!([{"Names": ["/x"]}]), &[cache], Reach::Active).is_err());
    }
}
