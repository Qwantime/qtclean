//! Docker volumes travel as tar streams. A short-lived helper container without a network
//! reads or writes the volume, and no container outlives the operation that started it.

use super::{
    fingerprint::Fingerprint,
    process::{Ended, Feed, Sink, run, tidy, tool},
};
use crate::docker::Containers;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::{self, PipeReader},
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

/// Counts the entries of the folder given as `$0`, finds the latest change time of any, sums
/// the sizes of its files and the change times of all its entries, with the tools of a
/// busybox image.
const FINGERPRINT: &str = "find \"$0\" -exec stat -c '%Z %s %F' {} + | awk '{ n++; t += $1; \
     if ($1 > m) m = $1; if ($3 == \"regular\") s += $2 } \
     END { printf \"%d %d %.0f %.0f\\n\", n, m, s, t }'";
/// Pulled only when no local image can serve.
const FALLBACK: &str = "alpine:3";
/// A question to the engine or a helper that only looks.
const SHORT: Duration = Duration::from_secs(60);
const PULL: Duration = Duration::from_secs(600);
/// How many local images are tried before the fallback is pulled.
const TRIED: usize = 4;

/// Each volume's fingerprint as it is now, or why it could not be taken. The engine is asked
/// once; each volume is looked at by a helper that mounts it read-only.
///
/// Only an image already on this computer is used: a look never reaches the network. Without
/// one the answer is an error of the kind `Unsupported`.
pub fn fingerprints(
    volumes: &[String],
) -> io::Result<BTreeMap<String, Result<Fingerprint, String>>> {
    let docker = Engine::here()?;
    let taken = volumes.iter().map(|volume| {
        let seen = named(volume).and_then(|()| match docker.exists(volume)? {
            true => docker.fingerprint(volume),
            false => Err(io::Error::other(format!("Том Docker {volume} не найден."))),
        });
        (volume.clone(), seen.map_err(|e| e.to_string()))
    });
    Ok(taken.collect())
}

/// One helper container under a name of its own: the `docker` arguments that start it.
/// Dropping it removes the container with its anonymous volumes, whether or not Docker has
/// already done so.
pub(super) struct Helper {
    name: String,
    line: Vec<String>,
}
impl Helper {
    pub(super) fn args(&self) -> Vec<&str> {
        self.line.iter().map(String::as_str).collect()
    }
}
impl Drop for Helper {
    fn drop(&mut self) {
        let mut remove = tool("docker");
        remove.args(["rm", "--force", "--volumes", &self.name]);
        let _ = tidy(remove, SHORT);
    }
}

fn docker(args: &[&str], limit: Option<Duration>) -> io::Result<(Ended, String)> {
    let mut command = tool("docker");
    command.args(args);
    let mut out = Vec::new();
    let mut keep = |line: &[u8]| {
        out.extend_from_slice(line);
        out.push(b'\n');
    };
    let ended = run(command, Feed::Nothing, Sink::Lines(&mut keep), limit)?;
    Ok((ended, String::from_utf8_lossy(&out).into_owned()))
}
fn refused(what: &str, ended: &Ended) -> io::Error {
    let said = ended
        .errors
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let said: String = said.chars().take(400).collect();
    io::Error::other(format!("{what} Ответ Docker: {said}"))
}
fn checked(args: &[&str], limit: Option<Duration>, what: &str) -> io::Result<String> {
    let (ended, out) = docker(args, limit)?;
    if ended.code == Some(0) {
        Ok(out)
    } else {
        Err(refused(what, &ended))
    }
}

/// Docker turns an unknown name into a new empty volume and reads a path as a bind mount, so
/// only a plain volume name ever reaches it.
pub(super) fn named(volume: &str) -> io::Result<()> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_.-".contains(&b);
    let first = volume.bytes().next();
    if first.is_some_and(|b| b.is_ascii_alphanumeric()) && volume.bytes().all(plain) {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "«{volume}» не имя тома Docker: допустимы латинские буквы, цифры и знаки _ . - \
             после первой буквы или цифры."
        )))
    }
}

/// Local images with busybox tools, best first: the base images themselves, then images
/// built on them.
fn candidates(listing: &str) -> Vec<&str> {
    // Only Docker's own images carry these bare names.
    let built_on = |image: &&str| !matches!(image.split_once(':'), Some(("alpine" | "busybox", _)));
    let mut images: Vec<&str> = listing
        .lines()
        .filter(|image| !image.contains("<none>"))
        .filter(|image| image.contains("alpine") || image.contains("busybox"))
        .collect();
    images.sort_unstable();
    images.dedup();
    images.sort_by_key(built_on);
    images.truncate(TRIED);
    images
}

/// The image the helper containers of one operation ran from.
#[derive(Clone, Serialize)]
pub(super) struct HelperImage {
    image: String,
    /// No local image could serve, so this one was downloaded during the operation.
    pulled: bool,
}
/// The local Docker engine with the helper image chosen for this operation.
pub(super) struct Engine {
    helper: HelperImage,
    containers: serde_json::Value,
}
impl Engine {
    /// Confirms that the engine answers and picks an image that has `tar` and what the
    /// fingerprint needs. The network is used only when no local image can serve.
    pub(super) fn connect() -> io::Result<Self> {
        Self::connect_with(true)
    }
    /// The same with a local image only, for a look that must not reach the network.
    fn here() -> io::Result<Self> {
        Self::connect_with(false)
    }
    fn connect_with(pull: bool) -> io::Result<Self> {
        let containers = match Containers::observe()? {
            Containers::Listed(list) => list,
            Containers::Stopped => {
                return Err(io::Error::other(
                    "Docker не запущен. Запустите Docker Desktop и повторите.",
                ));
            }
            Containers::Absent => {
                return Err(io::Error::other("Docker не найден на компьютере."));
            }
        };
        let listing = checked(
            &["image", "ls", "--format", "{{.Repository}}:{{.Tag}}"],
            Some(SHORT),
            "Docker не показал локальные образы.",
        )?;
        let mut engine = Self {
            helper: HelperImage {
                image: FALLBACK.into(),
                pulled: false,
            },
            containers,
        };
        let local = candidates(&listing);
        if local.into_iter().any(|image| engine.serves(image)) {
            return Ok(engine);
        }
        if !pull {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Нет локального образа, чтобы заглянуть в том.",
            ));
        }
        checked(
            &["pull", "--quiet", FALLBACK],
            Some(PULL),
            "Для чтения томов нужен образ с tar, а локального нет. Загрузить alpine:3 не удалось.",
        )?;
        engine.helper.pulled = true;
        if engine.serves(FALLBACK) {
            Ok(engine)
        } else {
            Err(io::Error::other(
                "Образ alpine:3 загружен, но контейнер из него не запускается.",
            ))
        }
    }
    /// Takes the image as the helper if a container from it starts, has `tar`, and takes a
    /// fingerprint with the very script a volume's is taken with.
    fn serves(&mut self, image: &str) -> bool {
        self.helper.image = image.into();
        let script = format!("tar -cf /dev/null /etc/hostname && {FINGERPRINT}");
        let probe = self.helper("sh", &[], &["-c", &script, "/etc"]);
        let answer = docker(&probe.args(), Some(SHORT));
        answer.is_ok_and(|(ended, said)| {
            ended.code == Some(0) && said.trim().parse::<Fingerprint>().is_ok()
        })
    }
    /// Lists the containers once more, for `users`.
    pub(super) fn look(&mut self) -> io::Result<()> {
        if let Containers::Listed(list) = Containers::observe()? {
            self.containers = list;
        }
        Ok(())
    }
    /// The volume's fingerprint, taken by a helper that mounts it read-only: every entry is
    /// looked at once, in the engine's own clock.
    pub(super) fn fingerprint(&self, volume: &str) -> io::Result<Fingerprint> {
        let mount = format!("{volume}:/v:ro");
        let helper = self.helper("sh", &["--volume", &mount], &["-c", FINGERPRINT, "/v"]);
        let what = "Не удалось снять отпечаток тома.";
        checked(&helper.args(), None, what)?.parse()
    }
    /// When Docker says the volume was created, as it spells it.
    pub(super) fn created(&self, volume: &str) -> io::Result<Option<String>> {
        let args = [
            "volume",
            "inspect",
            "--format",
            "{{json .CreatedAt}}",
            volume,
        ];
        let said = checked(&args, Some(SHORT), "Docker не ответил, когда создан том.")?;
        Ok(serde_json::from_str::<String>(said.trim())
            .ok()
            .filter(|at| !at.is_empty()))
    }
    pub(super) fn image(&self) -> HelperImage {
        self.helper.clone()
    }
    fn helper(&self, entry: &str, options: &[&str], args: &[&str]) -> Helper {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let (process, next) = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let name = format!("qtclean-vault-{process}-{next}");
        let mut line: Vec<String> = [
            "run",
            "--rm",
            // The tools do not handle signals themselves: as the first process of a container
            // they would ignore a request to stop.
            "--init",
            "--name",
            &name,
            "--label",
            "dev.qtclean.vault=helper",
            "--pull",
            "never",
            "--network",
            "none",
            // The stream must not be copied into the container log inside the Docker VM.
            "--log-driver",
            "none",
            "--no-healthcheck",
            // Every file of the volume is read and its owner restored, whoever that is.
            "--user",
            "0:0",
            "--entrypoint",
            entry,
        ]
        .map(String::from)
        .into();
        line.extend(options.iter().map(|option| option.to_string()));
        line.push(self.helper.image.clone());
        line.extend(args.iter().map(|arg| arg.to_string()));
        Helper { name, line }
    }

    /// Whether the volume exists. Only Docker's own "no such volume" counts as no: the answer
    /// decides whether data may be written, so any other failure is an error.
    pub(super) fn exists(&self, volume: &str) -> io::Result<bool> {
        let (ended, _) = docker(&["volume", "inspect", volume], Some(SHORT))?;
        match ended.code {
            Some(0) => Ok(true),
            _ if ended.errors.to_lowercase().contains("no such volume") => Ok(false),
            _ => Err(refused("Docker не ответил, есть ли такой том.", &ended)),
        }
    }
    pub(super) fn create(&self, volume: &str) -> io::Result<()> {
        let args = ["volume", "create", volume];
        checked(&args, Some(SHORT), "Docker не создал том.").map(drop)
    }
    /// Running containers that have the volume mounted.
    pub(super) fn users(&self, volume: &str) -> Vec<String> {
        let mounted = |container: &&serde_json::Value| {
            matches!(
                container["State"].as_str(),
                Some("running" | "paused" | "restarting")
            ) && container["Mounts"].as_array().is_some_and(|mounts| {
                mounts
                    .iter()
                    .any(|mount| mount["Type"] == "volume" && mount["Name"] == volume)
            })
        };
        let name = |container: &serde_json::Value| {
            let name = container["Names"][0].as_str().unwrap_or_default();
            name.trim_start_matches('/').to_owned()
        };
        let list = self.containers.as_array();
        list.into_iter()
            .flatten()
            .filter(mounted)
            .map(name)
            .collect()
    }
    pub(super) fn is_empty(&self, volume: &str) -> io::Result<bool> {
        let mount = format!("{volume}:/v:ro");
        let helper = self.helper("ls", &["--volume", &mount], &["-A", "/v"]);
        let listed = checked(&helper.args(), Some(SHORT), "Не удалось заглянуть в том.")?;
        Ok(listed.trim().is_empty())
    }
    /// Removes everything inside the volume and keeps the volume itself with its labels.
    pub(super) fn wipe(&self, volume: &str) -> io::Result<()> {
        let mount = format!("{volume}:/v");
        let args = ["/v", "-mindepth", "1", "-delete"];
        let helper = self.helper("find", &["--volume", &mount], &args);
        // A volume with millions of files takes as long as it takes.
        let what = "Не удалось очистить том: часть его содержимого уже могла быть удалена.";
        checked(&helper.args(), None, what).map(drop)
    }
    /// The command that writes the volume to stdout as a tar stream. The volume is mounted
    /// read-only. The container lives no longer than the returned helper.
    pub(super) fn pack(&self, volume: &str) -> io::Result<Helper> {
        // Docker would create a missing volume and hand over an empty one.
        if !self.exists(volume)? {
            return Err(io::Error::other(format!("Том Docker {volume} не найден.")));
        }
        let mount = format!("{volume}:/v:ro");
        let args = ["--numeric-owner", "-cf", "-", "-C", "/v", "."];
        Ok(self.helper("tar", &["--volume", &mount], &args))
    }
    /// Unpacks a tar stream into the volume.
    pub(super) fn unpack(&self, volume: &str, stream: PipeReader) -> io::Result<()> {
        let mount = format!("{volume}:/v");
        let args = ["--numeric-owner", "-xf", "-", "-C", "/v"];
        let helper = self.helper("tar", &["--interactive", "--volume", &mount], &args);
        let mut command = tool("docker");
        command.args(helper.args());
        let ended = run(command, Feed::Pipe(stream), Sink::Nowhere, None)?;
        if ended.code == Some(0) {
            Ok(())
        } else {
            Err(refused("Не удалось распаковать том.", &ended))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_volume_name_reaches_docker() {
        for good in ["pg", "shop_pgdata", "a.b-c_1", "0day"] {
            assert!(named(good).is_ok(), "{good}");
        }
        for bad in [
            "", "-v", ".hidden", "_x", "a/b", "/Users/a", "a:b", "a b", "том", "a\n", "$(id)",
        ] {
            let reason = named(bad).unwrap_err().to_string();
            assert!(reason.contains("не имя тома Docker"), "{bad:?}");
        }
    }

    #[test]
    fn a_local_busybox_image_is_preferred_and_base_images_come_first() {
        let listing = "mysql:8.0\nredis:7.4-alpine\nnginx:alpine\n<none>:<none>\nalpine:<none>\n\
                       registry.local/busybox:1.36\npython:3.12-alpine\nnginx:alpine\n\
                       postgres:16-alpine\nalpine:3.20\n";
        assert_eq!(
            candidates(listing),
            [
                "alpine:3.20",
                "nginx:alpine",
                "postgres:16-alpine",
                "python:3.12-alpine"
            ]
        );
        assert!(candidates("mysql:8.0\nwordpress:php8.3-apache\n").is_empty());
    }

    #[test]
    fn a_helper_is_isolated_and_reads_the_volume_only() {
        let helper = HelperImage {
            image: "alpine:3.20".into(),
            pulled: false,
        };
        let engine = Engine {
            helper,
            containers: serde_json::json!([
                {"Names": ["/db"], "State": "running",
                 "Mounts": [{"Type": "volume", "Name": "pg"}]},
                {"Names": ["/old"], "State": "exited",
                 "Mounts": [{"Type": "volume", "Name": "pg"}]},
                {"Names": ["/web"], "State": "running",
                 "Mounts": [{"Type": "bind", "Source": "/pg"}]},
            ]),
        };
        assert_eq!(engine.users("pg"), ["db"]);
        assert!(engine.users("other").is_empty());
        // The helpers are never started, so there is no container for a drop to remove.
        let mount = ["--volume", "pg:/v:ro"];
        let helper = engine.helper("tar", &mount, &["-cf", "-"]);
        let next = engine.helper("tar", &mount, &["-cf", "-"]);
        let line = helper.args().join(" ");
        assert!(
            line.starts_with("run --rm --init --name qtclean-vault-"),
            "{line}"
        );
        for part in [
            "--pull never",
            "--network none",
            "--log-driver none",
            "--user 0:0 --entrypoint tar --volume pg:/v:ro alpine:3.20 -cf -",
        ] {
            assert!(line.contains(part), "{part}: {line}");
        }
        assert_ne!(helper.name, next.name);
        std::mem::forget((helper, next));
    }
}
