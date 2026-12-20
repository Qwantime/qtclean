//! A throwaway place for one vault test. The repository, the source trees, restic's cache and
//! the app's folder live in a temporary folder, and keychain items get a service name of their
//! own that is cleared when the lab is dropped. Nothing of the owner's is read or written.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;
use walkdir::WalkDir;

const SECURITY: &str = "/usr/bin/security";

pub struct Lab {
    dir: TempDir,
    service: String,
}
impl Lab {
    pub fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let unique = dir.path().file_name().unwrap().to_string_lossy();
        let service = format!("dev.qtclean.vault.test{}", unique.to_lowercase());
        Self { dir, service }
    }
    /// A lab and the restic binary the engine found, or a note that the test is skipped: CI
    /// has no restic.
    pub fn with_restic() -> Option<(Self, PathBuf)> {
        let lab = Self::new();
        let found = lab.done(&["status"])["restic"]["path"]
            .as_str()
            .map(PathBuf::from);
        if found.is_none() {
            eprintln!("restic не установлен: проверка пропущена");
        }
        found.map(|restic| (lab, restic))
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }
    /// A command that keeps restic's cache and the keychain items apart from the owner's.
    pub fn tool(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        command.env("RESTIC_CACHE_DIR", self.path("cache"));
        command.env("QTCLEAN_VAULT_KEYCHAIN", &self.service);
        command
    }
    fn fed(mut command: Command, input: &[u8]) -> Output {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
    /// One vault command with the lab's `--config`.
    pub fn run(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.tool(env!("CARGO_BIN_EXE_qtclean"));
        command
            .arg("vault")
            .args(args)
            .arg("--config")
            .arg(self.path("app"));
        Self::fed(command, input.as_bytes())
    }
    /// The document of a command that must succeed. Whatever it writes beside the document is
    /// progress.
    pub fn done(&self, args: &[&str]) -> Value {
        let out = self.run(args, "");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
        for line in said.lines() {
            let step: Value = serde_json::from_str(line).unwrap();
            assert!(
                step["progress"].is_string() && step["bytes_done"].is_u64(),
                "{line}"
            );
        }
        serde_json::from_slice(&out.stdout).unwrap()
    }
    /// The reason of a refusal. A refused command prints no document.
    pub fn refused(&self, args: &[&str], input: &str) -> String {
        let out = self.run(args, input);
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
        String::from_utf8(out.stderr).unwrap()
    }
    /// A new repository without a password.
    pub fn setup(&self) -> String {
        let repo = self.path("repo").to_str().unwrap().to_owned();
        let made = self.done(&["setup", "--repo", &repo, "--password", "none"]);
        assert_eq!(made["created"], true);
        repo
    }
    /// restic run directly, the way the owner would by hand.
    pub fn by_hand(&self, restic: &Path, args: &[&str], input: &[u8]) -> bool {
        let mut command = self.tool(restic);
        command.args(args);
        Self::fed(command, input).status.success()
    }
    pub fn keychain_items(&self) -> bool {
        let mut find = Command::new(SECURITY);
        find.args(["find-generic-password", "-s", &self.service]);
        cfg!(target_os = "macos") && find.output().is_ok_and(|out| out.status.success())
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        // A test leaves a few items at most. The bound keeps a keychain that refuses to
        // delete from holding the test forever.
        for _ in 0..8 {
            if !self.keychain_items() {
                break;
            }
            let mut delete = Command::new(SECURITY);
            let _ = delete
                .args(["delete-generic-password", "-s", &self.service])
                .output();
        }
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}
/// Several fields of a document, for one comparison.
pub fn pick(document: &Value, keys: &[&str]) -> Value {
    keys.iter().map(|key| document[*key].clone()).collect()
}
/// What a tree holds: every path with the kind of its entry, the mode and SHA-256 of a file,
/// the target of a link.
pub fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let entries = WalkDir::new(root).min_depth(1).into_iter();
    let seen = entries.map(Result::unwrap).map(|entry| {
        let what = if entry.file_type().is_symlink() {
            format!("link {}", fs::read_link(entry.path()).unwrap().display())
        } else if entry.file_type().is_dir() {
            "folder".into()
        } else {
            let mode = fs::symlink_metadata(entry.path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let hash = qtclean::model::hex(Sha256::digest(fs::read(entry.path()).unwrap()));
            format!("{mode:o} {hash}")
        };
        (entry.path().strip_prefix(root).unwrap().to_owned(), what)
    });
    seen.collect()
}
/// A small project: nested folders, names with spaces, brackets and Cyrillic, an empty file,
/// data that compresses and data that does not, an executable and a link.
pub fn project(root: &Path) {
    let noise = (0u32..300_000).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8);
    let noise: Vec<u8> = noise.collect();
    let lines = "2026-12-06 12:00:00 GET /api/items 200\n".repeat(10_000);
    let files: [(&str, &[u8]); 11] = [
        ("Cargo.toml", b"[package]"),
        ("src/main.rs", b"fn main() {}"),
        ("src/app/[slug]/page.tsx", b"a folder named with brackets"),
        (
            "src/app/s/page.tsx",
            b"a folder named with one of those letters",
        ),
        ("docs/заметки/план работ.md", "текст".as_bytes()),
        ("empty", b""),
        ("data.bin", &noise),
        ("access.log", lines.as_bytes()),
        ("run.sh", b"#!/bin/sh"),
        ("node_modules/pkg/index.js", b"module.exports = 1"),
        ("target/debug/app", &noise),
    ];
    for (name, content) in files {
        fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        fs::write(root.join(name), content).unwrap();
    }
    fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("src/main.rs", root.join("entry")).unwrap();
}
