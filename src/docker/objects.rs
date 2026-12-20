use super::bad;
use crate::model::{Finding, Group, Object, Origin, Ticket, Verdict, digest, now};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io,
    path::Path,
};

pub(super) fn items<'a>(v: &'a Value, group: &str, legacy: &str) -> io::Result<&'a [Value]> {
    let val = v
        .get(group)
        .and_then(|v| v.get("Items"))
        .or_else(|| v.get(legacy))
        .ok_or_else(bad)?;
    if val.is_null() {
        Ok(&[])
    } else {
        val.as_array().map(Vec::as_slice).ok_or_else(bad)
    }
}
fn field<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or("")
}
fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
fn short(id: &str) -> &str {
    id.strip_prefix("sha256:")
        .unwrap_or(id)
        .get(..12)
        .unwrap_or(id)
}
fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1e9)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}
fn sized(row: Finding, n: Option<u64>) -> Finding {
    match n {
        Some(size) => row.measured(size, false),
        None => row,
    }
}
pub(super) fn host_path(value: &str) -> &Path {
    Path::new(
        value
            .strip_prefix("/host_mnt/")
            .map_or(value, |_| &value["/host_mnt".len()..]),
    )
}
pub(super) fn image_id(id: &str) -> bool {
    id.strip_prefix("sha256:")
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()))
}
pub(super) fn cache_id(id: &str) -> bool {
    (12..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}
fn empty_tags(v: &Value) -> bool {
    v.is_null()
        || v.as_array().is_some_and(|a| {
            a.iter()
                .all(|t| t == "<none>:<none>" || t == "<none>@<none>")
        })
}
pub(super) fn image_ticket(v: &Value, daemon: &str) -> Option<Ticket> {
    let id = field(v, "Id");
    let created = v["Created"].as_u64()?;
    if !image_id(id)
        || v["Containers"].as_i64() != Some(0)
        || !empty_tags(v.get("RepoTags")?)
        || !empty_tags(v.get("RepoDigests")?)
        || created == 0
        || now().saturating_sub(created) < 7 * 86400
    {
        return None;
    }
    Some(Ticket::new(
        Object::DockerImage {
            daemon: daemon.into(),
            id: id.into(),
        },
        (created, &v["Size"]),
    ))
}
pub(super) fn cache_ticket(r: &Value, du: &Value, daemon: &str) -> Option<Ticket> {
    let id = field(r, "ID");
    if !cache_id(id)
        || du["ID"] != id
        || du["Type"] != "regular"
        || r["Type"] != "regular"
        || du["Mutable"] != false
        || du["Shared"] != false
        || du["Reclaimable"] != true
        || r["InUse"] != false
        || r["Shared"] != false
        || r["Size"].as_u64()? == 0
    {
        return None;
    }
    Some(Ticket::new(
        Object::DockerCache {
            daemon: daemon.into(),
            id: id.into(),
        },
        (
            &r["CreatedAt"],
            &r["LastUsedAt"],
            &r["UsageCount"],
            &r["Size"],
        ),
    ))
}

#[derive(Default)]
struct References {
    origins: BTreeSet<Origin>,
    containers: BTreeMap<String, String>,
}
impl References {
    fn apply(&self, mut row: Finding) -> Finding {
        row.connect(
            self.containers.keys().cloned(),
            self.origins.iter().cloned(),
        );
        row
    }
}
/// The id of the inventory row of one engine object.
pub(super) fn key(rule: &str, id: &str) -> String {
    digest(format!("{rule}:{id}").as_bytes())
}
fn compose<'a>(v: &'a Value, name: &str) -> &'a str {
    field(&v["Labels"], &format!("com.docker.compose.{name}"))
}
fn new(rule: &str, title: &str, state: Verdict, facts: Vec<String>, id: &str) -> Finding {
    Finding::new(rule, title, Group::Docker, state, None, facts).instance(id)
}
struct Graph {
    refs: HashMap<String, References>,
    compose: HashMap<String, BTreeSet<Origin>>,
}
impl Graph {
    fn container(&mut self, v: &Value) -> Option<Finding> {
        let id = v["Id"].as_str()?;
        let name = strings(&v["Names"])
            .next()
            .unwrap_or(id)
            .trim_start_matches('/');
        let mut facts = vec![
            format!("Состояние · {}", field(v, "State")),
            format!("Образ · {}", field(v, "Image")),
        ];
        let mut origins = BTreeSet::new();
        let cwd = Path::new(compose(v, "project.working_dir"));
        let project = compose(v, "project");
        if cwd.is_absolute() {
            origins.insert(Origin::new(cwd, "compose"));
            facts.push(format!("Compose · {project} / {}", compose(v, "service")));
            facts.push(cwd.display().to_string());
        }
        let image = field(v, "ImageID");
        let mut related = BTreeSet::new();
        if !image.is_empty() {
            related.insert(key("docker-image", image.trim_start_matches("sha256:")));
        }
        for m in v["Mounts"].as_array().into_iter().flatten() {
            match field(m, "Type") {
                "bind" => {
                    let host = host_path(field(m, "Source"));
                    if host.is_absolute() {
                        origins.insert(Origin::new(host, "bind"));
                        facts.push(format!("{} → {}", host.display(), field(m, "Destination")));
                    }
                }
                "volume" => {
                    let vol = field(m, "Name");
                    related.insert(key("docker-volume", vol));
                    facts.push(format!("{vol} → {}", field(m, "Destination")));
                }
                _ => {}
            }
        }
        if !project.is_empty() && cwd.is_absolute() {
            self.compose
                .entry(project.into())
                .or_default()
                .extend(origins.iter().cloned());
        }
        let mut row = new("docker-container", name, Verdict::Protected, facts, id);
        for resource in &related {
            let r = self.refs.entry(resource.clone()).or_default();
            r.containers.insert(row.id().into(), name.into());
            r.origins.extend(origins.iter().cloned());
        }
        row.connect(related, origins);
        Some(row.measured(v["SizeRw"].as_u64().unwrap_or(0), false))
    }
    fn resource(&self, v: &Value, row: Finding) -> Finding {
        let mut row = if let Some(r) = self.refs.get(row.id()) {
            r.apply(row)
        } else {
            row
        };
        if let Some(dirs) = self
            .compose
            .get(compose(v, "project"))
            .filter(|_| !compose(v, "project").is_empty())
        {
            for origin in dirs {
                row = row.with_origin(
                    &origin.directory,
                    if origin.relation == "compose" {
                        "compose_label"
                    } else {
                        &origin.relation
                    },
                );
            }
        }
        row
    }
}
fn image(v: &Value, graph: &Graph, daemon: &str) -> Option<Finding> {
    let id = v["Id"].as_str()?;
    let label = strings(&v["RepoTags"])
        .find(|t| *t != "<none>:<none>")
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Образ без тега · {}", short(id)));
    let shared = v["SharedSize"].as_u64();
    let size = v["Size"].as_u64();
    let unique = size.zip(shared).and_then(|(n, s)| n.checked_sub(s));
    let mut facts = vec![
        id.into(),
        format!("Контейнеров по данным Engine · {}", v["Containers"]),
        format!(
            "Размер образа · {}. Общие слои · {}.",
            size.map(format_size).unwrap_or_else(|| "—".into()),
            shared.map(format_size).unwrap_or_else(|| "—".into())
        ),
    ];
    facts.push(
        "В списке указан размер уникальных слоёв. Локальная сборка может быть единственной копией."
            .into(),
    );
    let object = id.trim_start_matches("sha256:");
    let ticket =
        image_ticket(v, daemon).filter(|_| !graph.refs.contains_key(&key("docker-image", object)));
    let mut row = new(
        "docker-image",
        &label,
        if ticket.is_some() {
            Verdict::Review
        } else {
            Verdict::Protected
        },
        facts,
        object,
    );
    if let Some(action) = ticket {
        row = row.with_ticket(action);
    }
    let used = graph.refs.contains_key(&key("docker-image", object))
        || v["Containers"].as_i64().is_some_and(|n| n > 0);
    let state = if used {
        crate::timeline::Status::Current
    } else {
        crate::timeline::Status::Review
    };
    row = row.assessed(crate::timeline::Assessment::new(
        state,
        v["Created"].as_u64().filter(|n| *n > 0),
        if used {
            "Образ привязан к контейнеру. Показана дата создания."
        } else {
            "Показана дата создания образа. Возможна уникальная локальная сборка."
        },
    ));
    Some(sized(graph.resource(v, row), unique))
}
fn volume(v: &Value, graph: &Graph) -> Option<Finding> {
    let name = v["Name"].as_str()?;
    let usage = &v["UsageData"];
    let facts=vec![format!("Драйвер · {}. Ссылок контейнеров · {}.",field(v,"Driver"),usage["RefCount"]),"Том может содержать базы и единственные рабочие данные, в том числе после остановки сервиса.".into()];
    Some(sized(
        graph.resource(
            v,
            new("docker-volume", name, Verdict::Protected, facts, name),
        ),
        usage["Size"].as_u64(),
    ))
}
fn cache(v: &Value, live: Option<&&Value>, daemon: &str) -> Option<Finding> {
    let id = v["ID"].as_str()?;
    let ticket = live.and_then(|d| cache_ticket(v, d, daemon));
    let kind = field(v, "Type");
    let state = if ticket.is_some() {
        Verdict::Rebuildable
    } else {
        Verdict::Protected
    };
    let mut facts = vec![
        format!("BuildKit · {kind}"),
        id.into(),
        format!("Последнее использование · {}", field(v, "LastUsedAt")),
        format!(
            "Использований · {}. {}",
            v["UsageCount"],
            if v["Shared"] == true {
                "Слой используется совместно."
            } else {
                "Слой выделен отдельно."
            }
        ),
    ];
    if v["InUse"] == true {
        facts.push("Используется сборщиком.".into());
    }
    let mut row = new(
        "docker-cache",
        &format!("{kind} · {}", short(id)),
        state,
        facts,
        id,
    );
    if let Some(action) = ticket {
        row = row.with_ticket(action);
    }
    row.connect(
        strings(
            v.get("Parents")
                .or_else(|| v.get(" Parents"))
                .unwrap_or(&Value::Null),
        )
        .map(|p| key("docker-cache", p)),
        [],
    );
    Some(sized(row, v["Size"].as_u64()))
}
pub(super) fn inventory(
    data: &Value,
    du: &[Value],
    daemon: &str,
    detailed: bool,
) -> io::Result<Vec<Finding>> {
    let mut graph = Graph {
        refs: HashMap::new(),
        compose: HashMap::new(),
    };
    let mut rows = Vec::new();
    let builds: HashMap<_, _> = du.iter().map(|v| (field(v, "ID"), v)).collect();
    for (group, old, rule, title) in [
        (
            "ContainerUsage",
            "Containers",
            "docker-containers",
            "Контейнеры",
        ),
        ("ImageUsage", "Images", "docker-images", "Образы"),
        ("VolumeUsage", "Volumes", "docker-volumes", "Тома"),
        (
            "BuildCacheUsage",
            "BuildCache",
            "docker-build",
            "Кэш сборки",
        ),
    ] {
        let items = items(data, group, old)?;
        let start = rows.len();
        if detailed {
            for v in items {
                let row = match group {
                    "ContainerUsage" => graph.container(v),
                    "ImageUsage" => image(v, &graph, daemon),
                    "VolumeUsage" => volume(v, &graph),
                    _ => cache(v, builds.get(field(v, "ID")), daemon),
                };
                if let Some(item) = row {
                    rows.push(item);
                }
            }
        }
        let mut facts = vec![format!("Объектов · {}", items.len())];
        if let Some(n) = data[group]["Reclaimable"].as_u64() {
            facts.push(format!(
                "Оценка Docker для всей категории · {}. Выбранный объём рассчитывается отдельно.",
                format_size(n)
            ));
        }
        let mut summary = Finding::new(rule, title, Group::Docker, Verdict::Protected, None, facts);
        summary.connect(rows[start..].iter().map(|f| f.id().into()), []);
        rows.push(sized(summary, data[group]["TotalSize"].as_u64()));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn object_actions_require_positive_evidence() {
        let id = format!("sha256:{}", "a".repeat(64));
        let image =
            json!({"Id":id,"RepoTags":[],"RepoDigests":[],"Containers":0,"Created":1,"Size":50});
        assert!(image_ticket(&image, "local").is_some());
        for (k, v) in [
            ("RepoTags", json!(["mine:latest"])),
            ("RepoDigests", json!(["mine@sha256:test"])),
            ("Containers", json!(1)),
            ("Containers", json!(-1)),
            ("Created", json!(now())),
        ] {
            let mut live = image.clone();
            live[k] = v;
            assert!(image_ticket(&live, "local").is_none());
        }
        let cache = json!({"ID":"abcdefghijklmnopqrstuvwxy","Type":"regular","InUse":false,"Shared":false,"Size":40,"UsageCount":1,"LastUsedAt":"2025-02-01"});
        let du = json!({"ID":cache["ID"],"Type":"regular","Mutable":false,"Shared":false,"Reclaimable":true});
        let first = cache_ticket(&cache, &du, "local").unwrap();
        let mut reused = cache.clone();
        reused["UsageCount"] = json!(2);
        assert_ne!(Some(first), cache_ticket(&reused, &du, "local"));
        for (field, val) in [
            ("Shared", json!(true)),
            ("Mutable", json!(true)),
            ("Reclaimable", json!(false)),
            ("ID", json!("other")),
            ("Type", json!("source.local")),
        ] {
            let mut live = du.clone();
            live[field] = val;
            assert!(cache_ticket(&cache, &live, "local").is_none());
        }
    }
    #[test]
    fn stopped_containers_keep_shared_resources_and_distinct_projects() {
        let sha = format!("sha256:{}", "f".repeat(64));
        let container = |name: &str, cwd: &str| json!({"Id":name,"Names":[name],"ImageID":sha,"State":"exited","Labels":{"com.docker.compose.project.working_dir":cwd,"com.docker.compose.project":name},"Mounts":[{"Type":"volume","Name":"db","Destination":"/db"}]});
        let data = json!({"Containers":[container("a","/work/a"),container("b","/work/b")],"Images":[{"Id":sha,"Containers":0,"RepoTags":[],"RepoDigests":[],"Created":1,"Size":900,"SharedSize":800}],"Volumes":[{"Name":"db","UsageData":{"Size":1000,"RefCount":2}}],"BuildCache":[]});
        let rows = inventory(&data, &[], "local", true).unwrap();
        let mut index = crate::projects::Index::default();
        index.register(Path::new("/work/a"), Path::new("/work/a"));
        index.register(Path::new("/work/b"), Path::new("/work/b"));
        let mut rows = rows;
        index.connect(&mut rows, &[]);
        let projects = serde_json::to_value(index.finish()).unwrap();
        let objects = serde_json::to_value(rows).unwrap();
        let row = |rule: &str| {
            objects
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["rule"] == rule)
                .unwrap()
        };
        let vol = row("docker-volume");
        assert_eq!(vol["related"].as_array().unwrap().len(), 2);
        assert!(vol["action"].is_null());
        assert!(row("docker-image")["action"].is_null());
        assert_eq!(row("docker-image")["bytes"], 100);
        assert!(projects.as_array().unwrap().iter().all(|p| {
            p["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["finding_id"] == vol["id"])
        }));
    }
}
