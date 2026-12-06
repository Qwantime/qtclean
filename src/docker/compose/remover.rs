//! Taking down what was attributed to a folder: one request per object, by its exact id.
use super::{Kind, Member, hex, plain};
use crate::{
    docker::{Engine, bad, objects::image_id},
    host::command,
};
use serde_json::Value;
use std::io;

/// How long the engine may take over one change. Removing a large volume takes a while.
const PATIENCE: u64 = 600;

/// The engine's answer to a request that changes something.
struct Answer {
    status: u16,
    said: String,
}
impl Engine {
    /// Unlike `request`, the status and the engine's own words come back, so that a refusal
    /// can be told from a failure.
    fn act(&self, method: &str, path: &str) -> io::Result<Answer> {
        let (url, limit) = (format!("http://localhost{path}"), PATIENCE.to_string());
        let mut args = vec!["--disable", "--noproxy", "*", "--silent"];
        args.extend(["--max-time", &limit, "--unix-socket", &self.socket]);
        args.extend(["--request", method, "--write-out", "\n%{http_code}", &url]);
        let raw = command("curl", &args, None, PATIENCE + 5, 1024 * 1024)?.output()?;
        let text = String::from_utf8_lossy(&raw);
        let (body, status) = text.rsplit_once('\n').ok_or_else(bad)?;
        let said = serde_json::from_str::<Value>(body).ok();
        let said = said.and_then(|answer| answer["message"].as_str().map(str::to_owned));
        Ok(Answer {
            status: status.trim().parse().map_err(|_| bad())?,
            said: said.unwrap_or_default(),
        })
    }
}

/// Carries out what was decided about an estate, one named object at a time.
pub(crate) struct Remover {
    engine: Engine,
}
impl Remover {
    pub(crate) fn connect() -> io::Result<Self> {
        Engine::connect().map(|engine| Self { engine })
    }
    fn refused(action: &str, member: &Member, answer: &Answer) -> io::Error {
        io::Error::other(format!(
            "Docker отказался {action} {}: код {}. {}",
            member.name, answer.status, answer.said
        ))
    }
    fn switch(&self, container: &Member, verb: &str, action: &str) -> io::Result<()> {
        if container.kind != Kind::Container || !hex(&container.id) {
            return Err(bad());
        }
        let path = format!("/containers/{}/{verb}", container.id);
        let answer = self.engine.act("POST", &path)?;
        match answer.status {
            // Done, or already in that state.
            204 | 304 => Ok(()),
            _ => Err(Self::refused(action, container, &answer)),
        }
    }
    /// Returns once the container has stopped. One that is not running stays as it is.
    pub(crate) fn stop(&self, container: &Member) -> io::Result<()> {
        self.switch(container, "stop", "остановить контейнер")
    }
    /// Starts a container again after `stop`.
    pub(crate) fn start(&self, container: &Member) -> io::Result<()> {
        self.switch(container, "start", "запустить контейнер")
    }
    /// Removes one member by its exact id, without force. `Some` is the engine's reason to
    /// keep an image that something it knows of still needs.
    pub(crate) fn remove(&self, member: &Member) -> io::Result<Option<String>> {
        let id = &member.id;
        let (path, done) = match member.kind {
            Kind::Container if hex(id) => {
                self.stop(member)?;
                // Anonymous volumes are members of their own and are removed by name.
                (format!("/containers/{id}"), 204)
            }
            Kind::Volume if plain(id) => (format!("/volumes/{id}"), 204),
            // Untagged parent images are left alone.
            Kind::Image if image_id(id) => (format!("/images/{id}?noprune=1"), 200),
            Kind::Network if hex(id) => (format!("/networks/{id}"), 204),
            _ => return Err(bad()),
        };
        let answer = self.engine.act("DELETE", &path)?;
        match answer.status {
            status if status == done => Ok(None),
            409 if member.kind == Kind::Image => Ok(Some(answer.said)),
            _ => Err(Self::refused("удалить", member, &answer)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_id_of_the_kind_the_engine_gives_reaches_it() {
        let engine = Engine {
            context: "none".into(),
            socket: "/nonexistent/docker.sock".into(),
            identity: String::new(),
        };
        let remover = Remover { engine };
        let member = |kind, id: &str| Member {
            kind,
            id: id.into(),
            name: "x".into(),
            bytes: None,
            running: false,
            transient: false,
        };
        let digits = "a".repeat(64);
        for strange in [
            member(Kind::Volume, "../etc"),
            member(Kind::Volume, "a/b?force=1"),
            member(Kind::Container, "atlas-web-1"),
            member(Kind::Image, &digits),
            member(Kind::Network, "bridge"),
        ] {
            let refusal = remover.remove(&strange).unwrap_err().to_string();
            assert!(refusal.contains("не подтвердил"), "{strange:?}: {refusal}");
        }
        assert!(remover.stop(&member(Kind::Volume, &digits)).is_err());
        assert!(remover.start(&member(Kind::Image, &digits)).is_err());
    }
}
