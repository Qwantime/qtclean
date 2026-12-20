//! The vault against the real Docker engine: a volume goes in as a tar stream and comes back
//! identical. The two volumes it creates have unique names and are removed at the end.
#![cfg(unix)]
mod lab;
use lab::{Lab, pick, project, text, tree};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// The same engine the vault talks to: it does not follow these two variables either.
fn docker(args: &[&str]) -> Option<Output> {
    let mut command = Command::new("docker");
    command
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONTEXT");
    let out = command.args(args).output().ok()?;
    out.status.success().then_some(out)
}
struct Volumes([String; 2]);
impl Drop for Volumes {
    fn drop(&mut self) {
        docker(&["volume", "rm", "--force", &self.0[0], &self.0[1]]);
    }
}
/// What a tar stream holds, told the way `tree` tells a folder.
fn held(stream: &Path) -> BTreeMap<PathBuf, String> {
    let mut archive = tar::Archive::new(fs::File::open(stream).unwrap());
    let mut held = BTreeMap::new();
    for entry in archive.entries().unwrap() {
        let mut entry = entry.unwrap();
        let path = entry.path().unwrap().into_owned();
        let path: PathBuf = path
            .components()
            .filter(|part| part.as_os_str() != ".")
            .collect();
        let (mode, mut content) = (entry.header().mode().unwrap() & 0o777, Vec::new());
        entry.read_to_end(&mut content).unwrap();
        let what = match entry.header().entry_type() {
            tar::EntryType::Directory => "folder".into(),
            tar::EntryType::Symlink => {
                format!("link {}", entry.link_name().unwrap().unwrap().display())
            }
            _ => format!("{mode:o} {}", qtclean::model::hex(Sha256::digest(&content))),
        };
        held.insert(path, what);
    }
    held.remove(Path::new(""));
    held
}

#[test]
fn a_docker_volume_goes_into_the_vault_and_comes_back_identical() {
    let Some((lab, restic)) = Lab::with_restic() else {
        return;
    };
    if docker(&["version", "--format", "{{.Server.Version}}"]).is_none() {
        eprintln!("Docker недоступен: проверка пропущена");
        return;
    }
    let (repo, seed, source) = (lab.setup(), lab.path("seed"), lab.path("shop"));
    project(&seed);
    fs::create_dir_all(&source).unwrap();
    let unique = lab
        .path("")
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    let volume = format!("qtclean-vault-test{unique}");
    let volumes = Volumes([volume.clone(), format!("{volume}-copy")]);
    let copy = &volumes.0[1];

    // A snapshot made by hand, as before the vault existed: a tar stream without any tags.
    let mut stream = tar::Builder::new(Vec::new());
    stream.follow_symlinks(false);
    stream.append_dir_all(".", &seed).unwrap();
    let file = format!("/docker-volumes/{volume}.tar");
    let mut args = vec![
        "--repo",
        &repo,
        "--insecure-no-password",
        "--quiet",
        "backup",
    ];
    args.extend(["--stdin", "--stdin-filename", &file]);
    assert!(lab.by_hand(&restic, &args, &stream.into_inner().unwrap()));
    let old = lab.done(&["snapshots"]);
    assert_eq!(
        pick(&old[0], &["kind", "volume", "project"]),
        json!(["volume", null, null])
    );
    let old = old[0]["id"].as_str().unwrap();
    let wrong = lab.refused(&["restore", "--snapshot", old, "--original"], "");
    assert!(wrong.contains("хранит том Docker"), "{wrong}");

    // The stream fills a new volume, and the volume is saved through the vault.
    let filled = lab.done(&["restore", "--snapshot", old, "--volume", &volume]);
    assert_eq!(
        pick(&filled, &["created", "replaced"]),
        json!([true, false])
    );
    let saved = lab.done(&["backup", "--project", text(&source), "--volume", &volume]);
    eprintln!("образ-помощник: {}", saved["helper_image"]);
    let image = saved["helper_image"]["image"].as_str().unwrap();
    assert_eq!(filled["helper_image"], saved["helper_image"]);
    let new = &saved["snapshots"][1];
    assert_eq!(pick(new, &["kind", "volume"]), json!(["volume", volume]));
    let listed = lab.done(&["snapshots", "--project", "shop"]);
    let tags = [
        "qtclean",
        "docker-volume",
        &format!("volume:{volume}"),
        "project:shop",
    ];
    assert_eq!(listed[1]["tags"], json!(tags));
    let (folder, id) = (
        saved["snapshots"][0]["id"].as_str(),
        new["id"].as_str().unwrap(),
    );
    let not_a_volume = [
        "restore",
        "--snapshot",
        folder.unwrap(),
        "--volume",
        &volume,
    ];
    assert!(lab.refused(&not_a_volume, "").contains("а не том"));

    // A volume that holds data is replaced only on request.
    let into_copy = ["restore", "--snapshot", id, "--volume", copy];
    assert_eq!(lab.done(&into_copy)["created"], true);
    let full = lab.refused(&into_copy, "");
    assert!(
        full.contains("не пуст") && full.contains("--replace"),
        "{full}"
    );
    // What the volume held before goes away with the replacement.
    let mount = format!("{copy}:/v");
    let mut stray = vec![
        "run",
        "--rm",
        "--pull",
        "never",
        "--network",
        "none",
        "--user",
        "0:0",
    ];
    stray.extend([
        "--volume",
        &mount,
        "--entrypoint",
        "touch",
        image,
        "/v/stray",
    ]);
    assert!(docker(&stray).is_some());
    let replaced = lab.done(&[&into_copy[..], &["--replace"]].concat());
    assert_eq!(
        pick(&replaced, &["created", "replaced"]),
        json!([false, true])
    );

    // The copy, saved again and unfolded as a file, holds what the seed held: names, modes,
    // links and SHA-256 of every file.
    let twice = lab.done(&["backup", "--project", text(&source), "--volume", copy]);
    let (twice, out) = (
        twice["snapshots"][1]["id"].as_str().unwrap(),
        lab.path("stream"),
    );
    lab.done(&["restore", "--snapshot", twice, "--target", text(&out)]);
    assert_eq!(held(&out.join(format!("{copy}.tar"))), tree(&seed));

    // No helper container outlives its command.
    let left = docker(&[
        "ps",
        "--all",
        "--quiet",
        "--filter",
        "label=dev.qtclean.vault",
    ]);
    assert_eq!(String::from_utf8_lossy(&left.unwrap().stdout).trim(), "");
}
