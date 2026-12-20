//! What a Compose project folder owns on the local engine, and how it is taken down. Ownership
//! is read from the labels and mounts the engine reports. Every request names one object
//! attributed that way: nothing is pruned and nothing is forced.
mod remover;
#[cfg(test)]
mod tests;

use super::{
    Reached, bad,
    objects::{host_path, image_id, key},
    reach,
};
pub(crate) use remover::Remover;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Component, Path, PathBuf},
};

const WORKDIR: &str = "com.docker.compose.project.working_dir";
const PROJECT: &str = "com.docker.compose.project";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Container,
    Volume,
    Image,
    Network,
}
/// One object that belongs to the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Member {
    pub kind: Kind,
    /// What the engine knows the object by: an id, or the name of a volume.
    pub id: String,
    pub name: String,
    /// For a container: what it wrote outside its volumes, which no volume snapshot holds.
    pub bytes: Option<u64>,
    /// A container that can write to its volumes right now.
    pub running: bool,
    /// A container the engine removes by itself, with its unnamed volumes, once it stops.
    pub transient: bool,
    /// For a volume: when the engine says it was created, as the engine spells it.
    #[serde(skip)]
    pub created: Option<String>,
    /// For a container: the named volumes it mounts.
    #[serde(skip)]
    pub mounts: Vec<String>,
}
impl Member {
    pub(crate) fn new(kind: Kind, id: &str, name: &str, bytes: Option<u64>, running: bool) -> Self {
        Self {
            kind,
            id: id.into(),
            name: name.into(),
            bytes,
            running,
            transient: false,
            created: None,
            mounts: vec![],
        }
    }
    /// The id of this object's row in the inventory. Networks have none.
    pub(crate) fn row(&self) -> Option<String> {
        match self.kind {
            Kind::Container => Some(key("docker-container", &self.id)),
            Kind::Volume => Some(key("docker-volume", &self.id)),
            Kind::Image => Some(key("docker-image", self.id.trim_start_matches("sha256:"))),
            Kind::Network => None,
        }
    }
}
/// An object the folder uses that something outside it needs too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Kept {
    pub kind: Kind,
    pub name: String,
    pub reason: String,
}
/// Everything the engine lists at one moment, as it answered.
pub(crate) struct Census {
    pub containers: Value,
    pub volumes: Value,
    pub images: Value,
    pub networks: Value,
}
/// What belongs to one folder, in the order it is removed: containers, volumes, images,
/// networks.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Estate {
    pub members: Vec<Member>,
    pub kept: Vec<Kept>,
    /// Containers of other owners that mount the folder: each is a reason to leave it.
    pub intruders: Vec<String>,
}
/// What the local engine says about a folder at this moment.
pub(crate) enum Seen {
    /// No Docker installation on this host.
    Absent,
    Stopped,
    Listed(Estate),
}

/// Who mounts a volume, runs from an image or joins a network.
#[derive(Default)]
struct Users {
    ours: bool,
    others: BTreeSet<String>,
}
impl Users {
    fn note<'a>(all: &mut BTreeMap<&'a str, Self>, object: &'a str, ours: bool, user: &str) {
        let users = all.entry(object).or_default();
        if ours {
            users.ours = true;
        } else {
            users.others.insert(user.into());
        }
    }
    fn outside(&self) -> Option<String> {
        let names: Vec<&str> = self.others.iter().map(String::as_str).collect();
        (!names.is_empty()).then(|| names.join(", "))
    }
}

fn label<'a>(object: &'a Value, name: &str) -> &'a str {
    object["Labels"][name].as_str().unwrap_or("")
}
fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn hex(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
/// A volume name the engine and the archive both read as a name and nothing else.
fn plain(volume: &str) -> bool {
    volume
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric())
        && volume
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
/// The engine keeps the spelling Compose was started with: through a link or in another
/// letter case. The folder under check is canonical.
fn real(path: &str) -> PathBuf {
    let path = host_path(path);
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}
/// The folder a label names. A folder that is gone is taken as written, but only when it is
/// written in full and without steps back: `/Work/atlas/../other` is not inside `/Work/atlas`.
fn named(path: &str) -> Option<PathBuf> {
    let path = host_path(path);
    if !path.is_absolute() {
        return None;
    }
    let whole = |part: Component| matches!(part, Component::RootDir | Component::Normal(_));
    let as_written = || path.components().all(whole).then(|| path.to_path_buf());
    path.canonicalize().ok().or_else(as_written)
}
/// Docker gives a volume it created without a name a label, and older engines only a name of
/// 64 hexadecimal digits.
fn unnamed(volume: &str, listed: &Value) -> bool {
    let labels = listed["Labels"].as_object();
    labels.is_some_and(|labels| labels.contains_key("com.docker.volume.anonymous"))
        || (hex(volume) && labels.is_none_or(|labels| labels.is_empty()))
}

impl Estate {
    /// A container belongs to the folder when its Compose working directory is the folder or
    /// lies inside it, in any state. A volume belongs when a container of the folder mounts
    /// it, no other container does, and it was created for that Compose project or without a
    /// name for that container. An image belongs when a container of the folder runs from it
    /// and no other container does. A network belongs by the Compose project name of those
    /// containers. Whatever cannot be attributed this way is not listed at all.
    pub(crate) fn of(root: &Path, census: &Census) -> io::Result<Self> {
        if !root.is_absolute() {
            return Err(bad());
        }
        let mut estate = Self::default();
        let (mut names, mut names_outside) = (BTreeSet::new(), BTreeSet::new());
        let (mut volumes, mut images, mut networks) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for container in census.containers.as_array().ok_or_else(bad)? {
            let mut mounts = Vec::new();
            let id = container["Id"].as_str().filter(|id| hex(id));
            let (id, state) = id.zip(container["State"].as_str()).ok_or_else(bad)?;
            let name = container["Names"][0].as_str().unwrap_or(id);
            let name = name.trim_start_matches('/');
            let cwd = label(container, WORKDIR);
            let ours = !cwd.is_empty() && named(cwd).is_some_and(|cwd| cwd.starts_with(root));
            match label(container, PROJECT) {
                "" => {}
                project if ours => drop(names.insert(project)),
                project => drop(names_outside.insert(project)),
            }
            for mount in container["Mounts"].as_array().ok_or_else(bad)? {
                match mount["Type"].as_str() {
                    Some("volume") => {
                        if let Some(volume) = mount["Name"].as_str().filter(|n| !n.is_empty()) {
                            Users::note(&mut volumes, volume, ours, name);
                            mounts.push(volume.to_owned());
                        }
                    }
                    Some("bind") if !ours => {
                        let source = real(mount["Source"].as_str().ok_or_else(bad)?);
                        if source.starts_with(root) {
                            estate.intruders.push(format!(
                                "Контейнер {name} не из этого проекта подключает {} из его папки.",
                                source.display()
                            ));
                        }
                    }
                    _ => {}
                }
            }
            if let Some(image) = container["ImageID"].as_str() {
                Users::note(&mut images, image, ours, name);
            }
            let joined = container["NetworkSettings"]["Networks"].as_object();
            for network in joined.into_iter().flatten() {
                if let Some(network) = network.1["NetworkID"].as_str() {
                    Users::note(&mut networks, network, ours, name);
                }
            }
            if ours {
                let running = matches!(state, "running" | "paused" | "restarting");
                let settled = estate.settle((Kind::Container, id, name), None, running, None);
                if let Some(container) = settled {
                    container.mounts = mounts;
                }
            }
        }
        // Two folders can carry one Compose project name. What only the name ties to this
        // folder then stays.
        let shared_name = |project: &str| {
            names_outside.contains(project).then(|| {
                format!("имя проекта Compose «{project}» носят и контейнеры вне этой папки")
            })
        };
        let known: BTreeMap<&str, &Value> = list(&census.volumes["Volumes"])
            .iter()
            .filter_map(|volume| Some((volume["Name"].as_str()?, volume)))
            .collect();
        for (&volume, users) in volumes.iter().filter(|(_, users)| users.ours) {
            let Some(listed) = known.get(volume) else {
                continue;
            };
            let creator = label(listed, PROJECT);
            let reason = if let Some(others) = users.outside() {
                Some(format!(
                    "подключён также к контейнеру вне проекта: {others}"
                ))
            } else if !creator.is_empty() && !names.contains(creator) {
                Some(format!("создан другим проектом Compose: {creator}"))
            } else if creator.is_empty() && !unnamed(volume, listed) {
                // An external volume: Compose itself never removes one.
                Some("создан не этим проектом Compose: владелец решает о нём отдельно".into())
            } else if !plain(volume) {
                Some("имя тома не годится для архива".into())
            } else {
                shared_name(creator)
            };
            let settled = estate.settle((Kind::Volume, volume, volume), None, false, reason);
            if let Some(member) = settled {
                member.created = listed["CreatedAt"].as_str().map(str::to_owned);
            }
        }
        let known: BTreeMap<&str, &Value> = list(&census.images)
            .iter()
            .filter_map(|image| Some((image["Id"].as_str()?, image)))
            .collect();
        for (&image, users) in images.iter().filter(|(_, users)| users.ours) {
            let Some(listed) = known.get(image).filter(|_| image_id(image)) else {
                continue;
            };
            let mut tags = list(&listed["RepoTags"]).iter().filter_map(Value::as_str);
            let tag = tags.find(|tag| *tag != "<none>:<none>");
            let short = image.get(7..19).unwrap_or(image);
            let name = tag.map_or_else(|| format!("без имени · {short}"), str::to_owned);
            let reason = users
                .outside()
                .map(|others| format!("из него создан также контейнер вне проекта: {others}"));
            let size = listed["Size"].as_u64();
            estate.settle((Kind::Image, image, &name), size, false, reason);
        }
        for network in list(&census.networks) {
            let creator = label(network, PROJECT);
            let id = network["Id"].as_str().filter(|id| hex(id));
            let Some(id) = id.filter(|_| names.contains(creator)) else {
                continue;
            };
            let others = networks.get(id).and_then(Users::outside);
            let reason = shared_name(creator).or_else(|| {
                others.map(|others| format!("к сети подключён контейнер вне проекта: {others}"))
            });
            let name = network["Name"].as_str().unwrap_or(id);
            estate.settle((Kind::Network, id, name), None, false, reason);
        }
        let order =
            |a: &Member, b: &Member| (a.kind, &a.name, &a.id).cmp(&(b.kind, &b.name, &b.id));
        estate.members.sort_by(order);
        estate
            .kept
            .sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        Ok(estate)
    }
    /// The object as a member, or as kept with the reason. The member is returned to be told
    /// more.
    fn settle(
        &mut self,
        (kind, id, name): (Kind, &str, &str),
        bytes: Option<u64>,
        running: bool,
        reason: Option<String>,
    ) -> Option<&mut Member> {
        let name = name.to_owned();
        match reason {
            Some(reason) => {
                self.kept.push(Kept { kind, name, reason });
                None
            }
            None => {
                self.members
                    .push(Member::new(kind, id, &name, bytes, running));
                self.members.last_mut()
            }
        }
    }
}

/// Lists the engine once and attributes what it holds to the folder. Each container of the
/// folder is then asked what the list does not tell: how much it wrote outside its volumes,
/// and whether the engine removes it once it stops.
pub(crate) fn survey(root: &Path) -> io::Result<Seen> {
    let engine = match reach()? {
        Reached::Absent => return Ok(Seen::Absent),
        Reached::Stopped => return Ok(Seen::Stopped),
        Reached::Engine(engine) => engine,
    };
    let census = Census {
        containers: engine.request("GET", "/containers/json?all=1")?,
        volumes: engine.request("GET", "/volumes")?,
        images: engine.request("GET", "/images/json")?,
        networks: engine.request("GET", "/networks")?,
    };
    let mut estate = Estate::of(root, &census)?;
    let containers = estate.members.iter_mut();
    for container in containers.filter(|member| member.kind == Kind::Container) {
        let asked = format!("/containers/{}/json?size=1", container.id);
        let detail = engine.request("GET", &asked)?;
        container.bytes = detail["SizeRw"].as_u64();
        container.transient = detail["HostConfig"]["AutoRemove"] == true;
    }
    Ok(Seen::Listed(estate))
}
