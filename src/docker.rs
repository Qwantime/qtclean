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
        let mut engine = Self {
            context: name,
            socket: socket.into(),
            identity: String::new(),
        };
        let info = engine.request("GET", "/info")?;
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

pub(crate) fn check_project(root: &Path) -> io::Result<()> {
    check_host(&[root], true)
}
pub(crate) fn check_mounts(paths: &[&Path]) -> io::Result<()> {
    check_host(paths, false)
}
fn check_host(paths: &[&Path], compose: bool) -> io::Result<()> {
    // A stopped Compose service still retains its host data. For paths unrelated to Docker
    // installations the absence of a client is normal.
    if !std::env::home_dir().is_some_and(|h| h.join(".docker").is_dir())
        && !Path::new("/var/run/docker.sock").exists()
    {
        return Ok(());
    }
    let engine = Engine::connect()?;
    let list = engine.request("GET", "/containers/json?all=1")?;
    for c in list.as_array().ok_or_else(bad)? {
        if compose && let Some(cwd) = c["Labels"]["com.docker.compose.project.working_dir"].as_str()
        {
            let cwd = objects::host_path(cwd);
            if paths
                .iter()
                .any(|p| cwd.starts_with(p) || p.starts_with(cwd))
            {
                return Err(io::Error::other(
                    "Корень связан с зарегистрированным проектом Compose.",
                ));
            }
        }
        for mount in c["Mounts"].as_array().ok_or_else(bad)? {
            if mount["Type"] == "bind" {
                let source = objects::host_path(mount["Source"].as_str().ok_or_else(bad)?);
                if paths
                    .iter()
                    .any(|p| source.starts_with(p) || p.starts_with(source))
                {
                    return Err(io::Error::other(
                        "папку использует привязка контейнера Docker",
                    ));
                }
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
