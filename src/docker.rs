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
    let out = std::str::from_utf8(&raw).map_err(io::Error::other)?;
    let (name, endpoint) = out.trim().split_once('\n').ok_or_else(bad)?;
    if !endpoint.starts_with("unix:///") && !endpoint.starts_with("npipe:////./pipe/") {
        return Err(bad());
    }
    Ok((name.into(), endpoint.into()))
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
        if name.starts_with('-')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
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
        let info = engine.request("GET", "/info").map_err(|_| stopped())?;
        let id = info["ID"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(bad)?;
        engine.identity = crate::model::digest(format!("{socket}\0{id}").as_bytes());
        Ok(engine)
    }
    fn request(&self, method: &str, path: &str) -> io::Result<Value> {
        let url = format!("http://localhost{path}");
        let raw = command(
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
        )?
        .output()?;
        Ok(serde_json::from_slice(&raw)?)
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
        let values = |key: &str| -> Vec<&str> {
            info.lines()
                .filter_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    (k == key).then(|| v.trim())
                })
                .collect()
        };
        if values("Driver") == ["docker"]
            && values("Endpoint") == [self.context.as_str()]
            && values("Status") == ["running"]
        {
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
/// The whole project: every container and Compose registration counts, so the daemon must answer.
pub(crate) fn check_project(root: &Path) -> io::Result<()> {
    check_host(&[root], Reach::Declared)
}
/// Regenerable objects: a stopped daemon or a stopped container cannot be using them.
pub(crate) fn check_mounts(paths: &[&Path]) -> io::Result<()> {
    check_host(paths, Reach::Active)
}
fn check_host(paths: &[&Path], reach: Reach) -> io::Result<()> {
    // For paths unrelated to Docker installations the absence of a client is normal.
    if !std::env::home_dir().is_some_and(|h| h.join(".docker").is_dir())
        && !Path::new("/var/run/docker.sock").exists()
    {
        return Ok(());
    }
    let engine = match Engine::connect() {
        Err(e) if reach == Reach::Active && e.kind() == io::ErrorKind::NotConnected => {
            return Ok(());
        }
        other => other?,
    };
    conflict(
        &engine.request("GET", "/containers/json?all=1")?,
        paths,
        reach,
    )
}
fn conflict(containers: &Value, paths: &[&Path], reach: Reach) -> io::Result<()> {
    let overlaps = |other: &Path| {
        paths
            .iter()
            .any(|p| other.starts_with(p) || p.starts_with(other))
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
            return Err(io::Error::other(
                "Корень связан с зарегистрированным проектом Compose.",
            ));
        }
        for mount in c["Mounts"].as_array().ok_or_else(bad)? {
            if mount["Type"] == "bind"
                && overlaps(objects::host_path(
                    mount["Source"].as_str().ok_or_else(bad)?,
                ))
            {
                let name = c["Names"][0].as_str().unwrap_or_default();
                let name = name.trim_start_matches('/');
                return Err(io::Error::other(match reach {
                    Reach::Active => format!(
                        "Папку держит работающий контейнер {name}. Остановите его и повторите."
                    ),
                    Reach::Declared => {
                        format!("Папка подключена к контейнеру {name}. Сначала удалите контейнер.")
                    }
                }));
            }
        }
    }
    Ok(())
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

    #[test]
    fn only_a_container_that_can_hold_files_blocks_a_regenerable_object() {
        let cache = Path::new("/Work/atlas/.next/cache/webpack/0.pack");
        for state in ["running", "paused", "restarting"] {
            let refusal = conflict(&container(state), &[cache], Reach::Active).unwrap_err();
            assert!(refusal.to_string().contains("atlas-web-1"));
        }
        for state in ["exited", "created", "dead"] {
            conflict(&container(state), &[cache], Reach::Active).unwrap();
        }
        let elsewhere = Path::new("/Work/other/target");
        conflict(&container("running"), &[elsewhere], Reach::Active).unwrap();
    }

    #[test]
    fn unique_data_also_belongs_to_stopped_containers_and_compose() {
        let root = Path::new("/Work/atlas");
        assert!(conflict(&container("exited"), &[root], Reach::Declared).is_err());
        let mut unbound = container("exited");
        unbound[0]["Mounts"] = json!([]);
        let refusal = conflict(&unbound, &[root], Reach::Declared).unwrap_err();
        assert!(refusal.to_string().contains("Compose"));
        conflict(&unbound, &[Path::new("/Work/other")], Reach::Declared).unwrap();
    }

    #[test]
    fn an_incomplete_engine_answer_is_refused() {
        let cache = Path::new("/Work/atlas/target");
        assert!(conflict(&json!({}), &[cache], Reach::Active).is_err());
        assert!(conflict(&json!([{"Names": ["/x"]}]), &[cache], Reach::Active).is_err());
    }
}
