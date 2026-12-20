//! The stand for the whole-project tests: a disposable project under a private home folder,
//! the Docker objects of one run, the project server as the agent meets it, and the owner's
//! answer. Every Docker object has a name of the run and is removed by that name on every way
//! out; nothing else on the engine is asked to change.
use crate::lab::{Lab, project, text};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    thread,
    time::Duration,
};

const ENGINE: &str = env!("CARGO_BIN_EXE_qtclean");
/// What the container of a run writes into its volume.
pub const PAYLOAD: &str = "the only copy of the database";

/// The owner's Docker client and engine, as `tests/vault_volumes.rs` reaches them.
pub fn docker(args: &[&str]) -> Option<Output> {
    let mut command = Command::new("docker");
    command
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONTEXT");
    let out = command.args(args).output().ok()?;
    out.status.success().then_some(out)
}
fn lines(out: Option<Output>) -> BTreeSet<String> {
    let text = String::from_utf8(out.expect("docker lists its objects").stdout).unwrap();
    text.lines().map(str::to_owned).collect()
}
/// Every container, volume, image and network of the engine, by id.
pub fn everything() -> [BTreeSet<String>; 4] {
    [
        lines(docker(&["ps", "--all", "--quiet", "--no-trunc"])),
        lines(docker(&["volume", "ls", "--quiet"])),
        lines(docker(&["image", "ls", "--quiet", "--no-trunc"])),
        lines(docker(&["network", "ls", "--quiet", "--no-trunc"])),
    ]
}

/// The Docker objects of one run. Dropping it removes them by name, whatever happened.
pub struct Stack {
    pub container: String,
    seed: String,
    /// The volume that holds the payload, created the way Compose creates one.
    pub volume: String,
    /// A volume made by hand and mounted as an external one: it is not the project's to go.
    pub external: String,
    /// Every volume of the project in the order of their names. The image the container
    /// starts from may declare volumes of its own, which Docker then creates without a name.
    pub volumes: Vec<String>,
    pub image: String,
    pub network: String,
}
impl Stack {
    /// `None` with a note when the engine has no local image with a shell to start from.
    pub fn start(unique: &str, root: &Path) -> Option<Self> {
        let listing = docker(&["image", "ls", "--format", "{{.Repository}}:{{.Tag}}"])?;
        let listing = String::from_utf8_lossy(&listing.stdout).into_owned();
        let usable = |image: &&str| {
            !image.contains("<none>") && (image.contains("alpine") || image.contains("busybox"))
        };
        let mut images: Vec<&str> = listing.lines().filter(usable).collect();
        let built_on =
            |image: &&str| !(image.starts_with("alpine:") || image.starts_with("busybox:"));
        images.sort_by_key(built_on);
        let Some(&base) = images.first() else {
            eprintln!("нет локального образа с busybox: проверка пропущена");
            return None;
        };
        let mut stack = Self {
            container: format!("{unique}-db"),
            seed: format!("{unique}-seed"),
            volume: format!("{unique}_data"),
            external: format!("{unique}_external"),
            volumes: vec![format!("{unique}_data")],
            image: format!("{unique}-img:test"),
            network: format!("{unique}_default"),
        };
        // An image of this run alone: the base one may serve the owner's own containers.
        let made = |args: &[&str]| assert!(docker(args).is_some(), "docker {args:?}");
        made(&[
            "create",
            "--pull",
            "never",
            "--name",
            &stack.seed,
            base,
            "true",
        ]);
        made(&["commit", &stack.seed, &stack.image]);
        // With the volumes Docker created for it without a name, if the image declares any.
        made(&["rm", "--volumes", &stack.seed]);
        let project = format!("com.docker.compose.project={unique}");
        made(&["network", "create", "--label", &project, &stack.network]);
        made(&["volume", "create", "--label", &project, &stack.volume]);
        made(&["volume", "create", &stack.external]);
        let cwd = format!("com.docker.compose.project.working_dir={}", text(root));
        let (mount, beside) = (
            format!("{}:/data", stack.volume),
            format!("{}:/external", stack.external),
        );
        let write = format!("echo '{PAYLOAD}' > /data/note.txt && exec sleep 3600");
        let mut run = vec!["run", "--detach", "--init", "--pull", "never"];
        run.extend(["--name", &stack.container, "--network", &stack.network]);
        run.extend(["--label", &project, "--label", &cwd]);
        run.extend(["--volume", &mount, "--volume", &beside]);
        run.extend([&stack.image, "sh", "-c", &write]);
        made(&run);
        let mounts = "{{range .Mounts}}{{println .Name}}{{end}}";
        let mounted = lines(docker(&["inspect", "--format", mounts, &stack.container]));
        let own = |name: &String| !name.is_empty() && *name != stack.external;
        stack.volumes = mounted.into_iter().filter(own).collect();
        let written = || {
            let read = docker(&["exec", &stack.container, "cat", "/data/note.txt"]);
            read.is_some_and(|out| String::from_utf8_lossy(&out.stdout).trim() == PAYLOAD)
        };
        for _ in 0..100 {
            if written() {
                return Some(stack);
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("the container did not write into its volume");
    }
    /// The objects of this run that the engine still has.
    pub fn left(&self) -> Vec<&str> {
        let mut objects = vec![
            ("container", &self.container),
            ("image", &self.image),
            ("network", &self.network),
            ("volume", &self.external),
        ];
        objects.extend(self.volumes.iter().map(|volume| ("volume", volume)));
        objects.retain(|(kind, name)| docker(&[kind, "inspect", name]).is_some());
        objects.into_iter().map(|(_, name)| name.as_str()).collect()
    }
    pub fn running(&self) -> bool {
        let state = docker(&["inspect", "--format", "{{.State.Running}}", &self.container]);
        state.is_some_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "true")
    }
    /// Removes the volume the engine rightly left alone.
    pub fn remove_external(&self) {
        assert!(docker(&["volume", "rm", &self.external]).is_some());
    }
}
impl Drop for Stack {
    fn drop(&mut self) {
        docker(&["rm", "--force", "--volumes", &self.container]);
        docker(&["rm", "--force", "--volumes", &self.seed]);
        for volume in self.volumes.iter().chain([&self.volume, &self.external]) {
            docker(&["volume", "rm", "--force", volume]);
        }
        docker(&["network", "rm", &self.network]);
        docker(&["image", "rm", &self.image]);
    }
}

/// What the run put into the Finder Trash. Dropping it deletes exactly those items.
#[derive(Default)]

/// What a run of a test moved to the Trash, removed from there when the test ends. Only an
/// item that lies directly in a Trash folder and whose name holds the stand's own unique name
/// is removed: never anything else, and never the Trash folder itself.
pub struct Trashed(pub Vec<PathBuf>, String);
impl Trashed {
    pub fn new(unique: &str) -> Self {
        Self(Vec::new(), unique.into())
    }
}
impl Drop for Trashed {
    fn drop(&mut self) {
        let named = |path: Option<&Path>, name: &str| {
            path.and_then(Path::file_name)
                .is_some_and(|found| found == name)
        };
        for item in &self.0 {
            let folder = item.parent();
            // `~/.Trash`, or `.Trashes/<user>` on another disk.
            let in_trash =
                named(folder, ".Trash") || named(folder.and_then(Path::parent), ".Trashes");
            let ours = item
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| !self.1.is_empty() && name.contains(&self.1));
            if !in_trash || !ours {
                eprintln!(
                    "не убрано из Корзины, оставлено как есть: {}",
                    item.display()
                );
            } else if item.is_dir() {
                let _ = fs::remove_dir_all(item);
            } else {
                let _ = fs::remove_file(item);
            }
        }
    }
}

/// A disposable project under a private home folder, with its own app folder and archive.
pub struct Stand {
    pub lab: Lab,
    pub home: PathBuf,
    pub project: PathBuf,
    pub name: String,
    /// What makes the names of this run its own.
    pub unique: String,
}
impl Stand {
    pub fn new(lab: Lab) -> Self {
        let home = lab.path("home");
        let folder = lab.path("");
        let folder = folder.file_name().unwrap().to_string_lossy().to_lowercase();
        let unique: String = folder.chars().filter(char::is_ascii_alphanumeric).collect();
        let unique = format!("qtw{unique}");
        let name = format!("depot-{unique}");
        let root = home.join("Work").join(&name);
        project(&root);
        fs::write(root.join("package.json"), json!({"name": name}).to_string()).unwrap();
        // The identifier the project declares as its own, as an application does.
        let declared = json!({"identifier": format!("dev.qtclean.{unique}")});
        fs::write(root.join("tauri.conf.json"), declared.to_string()).unwrap();
        fs::write(root.join(".gitignore"), "node_modules\ntarget\n").unwrap();
        let stand = Self {
            lab,
            project: root,
            home,
            name,
            unique,
        };
        // One commit a remote has, one that exists only here, and work not committed at all.
        let remote = stand.home.join("remote.git");
        stand.git(&["init", "-q", "-b", "main"]);
        stand.git(&["init", "-q", "--bare", text(&remote)]);
        stand.git(&["add", "-A"]);
        stand.git(&["commit", "-q", "-m", "one"]);
        stand.git(&["remote", "add", "origin", text(&remote)]);
        stand.git(&["push", "-q", "origin", "main"]);
        fs::write(stand.project.join("src/lib.rs"), "pub fn two() {}").unwrap();
        stand.git(&["add", "-A"]);
        stand.git(&["commit", "-q", "-m", "two, never pushed"]);
        fs::write(stand.project.join("src/main.rs"), "fn main() { todo!() }").unwrap();
        fs::write(stand.project.join("notes.txt"), "not even staged").unwrap();
        // A neighbour that has nothing to do with any of it.
        let other = stand.home.join("Work/other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("Cargo.toml"), "[package]\nname = \"other\"\n").unwrap();
        fs::create_dir_all(stand.app()).unwrap();
        stand
    }
    pub fn app(&self) -> PathBuf {
        self.lab.path("app")
    }
    /// Git in the project, with the private home folder and no settings of the owner's.
    pub fn git(&self, args: &[&str]) {
        let author = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
        let mut git = Command::new("git");
        git.args(author).args(args).current_dir(&self.project);
        git.env("HOME", &self.home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        let out = git.output().unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }
    /// The engine with the private home folder and the lab's restic cache and keychain.
    fn engine(&self, args: &[&str]) -> Command {
        let mut command = self.lab.tool(ENGINE);
        command.args(args).env("HOME", &self.home);
        command
    }
    /// A leftover under the identifier the project declares, one that only shares the name
    /// of its folder, and the log of an agent session that ran in it.
    pub fn satellites(&self) -> [PathBuf; 3] {
        let caches = self.home.join("Library/Caches");
        let leftover = caches.join(format!("dev.qtclean.{}", self.unique));
        let by_name = caches.join(&self.name);
        for folder in [&leftover, &by_name] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("cache.bin"), vec![3; 9_000]).unwrap();
        }
        let spelled: String = text(&self.project)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let sessions = self.home.join(".claude/projects").join(spelled);
        fs::create_dir_all(&sessions).unwrap();
        let log = json!({"type": "user", "cwd": self.project, "message": "x"});
        fs::write(sessions.join("one.jsonl"), format!("{log}\n")).unwrap();
        [leftover, by_name, sessions]
    }
    /// Takes the inventory and returns the scan id and the project's id in it.
    pub fn scan(&self, docker: bool) -> (String, String) {
        let work = self.home.join("Work");
        let mut args = vec!["scan", "--root", text(&work)];
        if !docker {
            args.push("--no-docker");
        }
        let out = self.engine(&args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        fs::write(self.app().join("last.json"), &out.stdout).unwrap();
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let projects = report["projects"].as_array().unwrap();
        let ours = |p: &&Value| p["path"].as_str() == Some(text(&self.project));
        let id = projects.iter().find(ours).expect("the project is listed")["id"].clone();
        let scan = report["scan_id"].as_str().unwrap().to_owned();
        (scan, id.as_str().unwrap().to_owned())
    }
    pub fn whole(&self, command: &str, scan: &str, id: &str, confirm: Option<&str>) -> Output {
        self.keeping(command, scan, id, confirm, None)
    }
    /// `whole` with `--keep`, when it is given.
    pub fn keeping(
        &self,
        command: &str,
        scan: &str,
        id: &str,
        confirm: Option<&str>,
        keep: Option<&str>,
    ) -> Output {
        let (report, app) = (self.app().join("last.json"), self.app());
        let mut args = vec![command, "--report", text(&report), "--scan", scan];
        args.extend(["--project", id, "--config", text(&app)]);
        if let Some(token) = confirm {
            args.extend(["--confirm", token]);
        }
        if let Some(keep) = keep {
            args.extend(["--keep", keep]);
        }
        self.engine(&args).output().unwrap()
    }
    pub fn plan(&self, scan: &str, id: &str) -> Value {
        let out = self.whole("whole-plan", scan, id, None);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    /// The plan with `--keep`.
    pub fn plan_keeping(&self, scan: &str, id: &str, keep: &str) -> Value {
        let out = self.keeping("whole-plan", scan, id, None, Some(keep));
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    /// One vault command under the private home folder, with `input` on its stdin.
    pub fn vault(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.engine(&[&["vault"], args].concat());
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }
    pub fn desk(&self, access: &str, scan: &str, id: &str) -> Desk {
        let file = self.app().join("desk.json");
        let info = json!({"access": access, "project": id, "scan": scan});
        fs::write(&file, info.to_string()).unwrap();
        let mut server = self.engine(&["mcp", "--report-dir"]);
        server.arg(self.app()).args(["--project", id, "--desk"]);
        server.arg(&file);
        server.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut server = server.spawn().unwrap();
        Desk {
            requests: server.stdin.take().unwrap(),
            replies: BufReader::new(server.stdout.take().unwrap()),
            server,
            sent: 0,
        }
    }
}

/// The project server as the agent meets it.
pub struct Desk {
    server: Child,
    requests: ChildStdin,
    replies: BufReader<ChildStdout>,
    sent: u64,
}
impl Desk {
    /// Calls one tool. `Err` carries the text of a refused call.
    pub fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        self.sent += 1;
        let params = json!({"name": tool, "arguments": args});
        let line =
            json!({"jsonrpc": "2.0", "id": self.sent, "method": "tools/call", "params": params});
        writeln!(self.requests, "{line}").unwrap();
        let mut reply = String::new();
        self.replies.read_line(&mut reply).unwrap();
        let reply = serde_json::from_str::<Value>(&reply).unwrap()["result"].take();
        let text = reply["content"][0]["text"].as_str().unwrap().to_owned();
        if reply["isError"] == true {
            return Err(text);
        }
        Ok(serde_json::from_str::<Value>(&text).unwrap()["result"].take())
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}
/// The app allows the next request. `in_person` is the owner's own press on the request
/// shown: the answer then repeats its kind. Without it the app answers as it does on a
/// standing permission, where nobody has looked.
pub fn app_allows(folder: PathBuf, in_person: bool) -> thread::JoinHandle<Value> {
    thread::spawn(move || {
        loop {
            if let Ok(raw) = fs::read(folder.join("desk.ask"))
                && let Ok(request) = serde_json::from_slice::<Value>(&raw)
            {
                let mut reply = json!({"id": request["id"], "allow": true});
                if in_person {
                    reply["kind"] = request["kind"].clone();
                }
                fs::write(folder.join("desk.answer.tmp"), reply.to_string()).unwrap();
                fs::rename(folder.join("desk.answer.tmp"), folder.join("desk.answer")).unwrap();
                return request;
            }
            thread::sleep(Duration::from_millis(20));
        }
    })
}

/// Makes the engine of the owner's Docker client the default one under the private home
/// folder: a Docker context is a file there. `false` when the engine does not answer so.
pub fn mirror_docker(home: &Path) -> bool {
    let format = "{{.Endpoints.docker.Host}}";
    let Some(out) = docker(&["context", "inspect", "--format", format]) else {
        return false;
    };
    let host = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let name = "qtclean-test";
    let meta = home.join(".docker/contexts/meta");
    let meta = meta.join(qtclean::model::hex(Sha256::digest(name)));
    fs::create_dir_all(&meta).unwrap();
    let context = json!({"Name": name, "Metadata": {},
        "Endpoints": {"docker": {"Host": host, "SkipTLSVerify": false}}});
    fs::write(meta.join("meta.json"), context.to_string()).unwrap();
    let config = json!({"currentContext": name}).to_string();
    fs::write(home.join(".docker/config.json"), config).unwrap();
    let mut version = Command::new("docker");
    version.args(["version", "--format", "{{.Server.Version}}"]);
    version
        .env("HOME", home)
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONTEXT");
    version.output().is_ok_and(|out| out.status.success())
}
