//! A package without a local reference archive can still be inspected. Recycling a
//! package requires every installed file to match the lockfile's SHA-512 npm tarball.
use super::{Choice, Entry, Outcome, metadata_stamp, old};
use crate::{
    disk,
    host::git,
    model::{CleanupKind, digest, now},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};
use walkdir::WalkDir;

const CAP: u64 = 256 * 1024 * 1024;
fn invalid(msg: &str) -> io::Error {
    io::Error::other(msg)
}
fn json(path: &Path, cap: u64) -> Option<serde_json::Value> {
    serde_json::from_slice(&disk::small_file(path, cap).ok()?).ok()
}
struct Install<'a> {
    root: &'a Path,
    home: &'a Path,
    days: u16,
    lock: serde_json::Value,
    ignored: bool,
}
impl<'a> Install<'a> {
    fn open(home: &'a Path, root: &'a Path, days: u16) -> io::Result<Self> {
        let project = root
            .parent()
            .filter(|p| root.ends_with("node_modules") && disk::real_file(&p.join("package.json")))
            .ok_or_else(|| invalid("не подтверждена установка Node.js"))?;
        if !(1..=3650).contains(&days) || !disk::physical(root) {
            return Err(invalid("недопустимый путь или возраст"));
        }
        let lock = json(&project.join("package-lock.json"), 32 * 1024 * 1024).unwrap_or_default();
        let ignored = !disk::preserved(root)
            && git(project, &["check-ignore", "-q", "--", "node_modules/"])
                .is_ok_and(|r| r.success())
            && git(project, &["ls-files", "-z", "--", "node_modules/"])
                .and_then(|r| r.output())
                .is_ok_and(|v| v.is_empty());
        Ok(Self {
            root,
            home,
            days,
            lock,
            ignored,
        })
    }
    fn reference(&self, path: &Path) -> io::Result<PathBuf> {
        if !self.ignored {
            return Err(invalid("Git не подтвердил игнорируемую установку"));
        }
        if !disk::physical(path) {
            return Err(invalid("Ссылка на другую установку"));
        }
        if !old(path, now().saturating_sub(u64::from(self.days) * 86400)) {
            return Err(invalid("Недавно установлен или изменён"));
        }
        let pkg = path
            .strip_prefix(self.root)
            .map_err(io::Error::other)?
            .to_str()
            .ok_or_else(|| invalid("путь пакета недоступен"))?;
        let entry = &self.lock["packages"][format!("node_modules/{pkg}")];
        let hash = entry["integrity"]
            .as_str()
            .and_then(|i| i.strip_prefix("sha512-"))
            .and_then(|i| STANDARD.decode(i).ok())
            .filter(|k| k.len() == 64)
            .ok_or_else(|| invalid("Нет контрольной суммы в package-lock.json"))?;
        let hash: [u8; 64] = hash
            .try_into()
            .map_err(|_| invalid("недопустимый SHA-512"))?;
        let archive = format!("{:x}", sha2::digest::Output::<Sha512>::from(hash));
        let file = self
            .home
            .join(".npm/_cacache/content-v2/sha512")
            .join(&archive[..2])
            .join(&archive[2..4])
            .join(&archive[4..]);
        if !disk::physical(&file) || !disk::real_file(&file) {
            return Err(invalid("Нет локального архива для сверки содержимого"));
        }
        Ok(file)
    }
    fn choice(&self, path: &Path) -> io::Result<Choice> {
        let normalized = path.strip_prefix(self.root).map_err(io::Error::other)?;
        let parts: Vec<_> = normalized.components().collect();
        if !parts.iter().all(|c| matches!(c, Component::Normal(_)))
            || !(parts.len() == 1
                || (parts.len() == 2 && parts[0].as_os_str().to_string_lossy().starts_with('@')))
        {
            return Err(invalid("ожидается пакет верхнего уровня"));
        }
        let meta = fs::symlink_metadata(path)?;
        let (size, partial) = if meta.is_dir() && disk::physical(path) {
            disk::measure_group(path, &[path])[0].1
        } else {
            (0, true)
        };
        let name = normalized.to_string_lossy();
        let title = if let Some(version) =
            self.lock["packages"][format!("node_modules/{name}")]["version"].as_str()
        {
            format!("{name} · {version}")
        } else {
            name.into_owned()
        };
        let reference = self.reference(path);
        let reason = if partial {
            Some("Путь является ссылкой или измерен частично".into())
        } else {
            reference.as_ref().err().map(ToString::to_string)
        };
        let stamp = if let Ok(archive) = reference {
            digest(&serde_json::to_vec(&(
                metadata_stamp(path)?,
                archive,
                size,
            ))?)
        } else {
            String::new()
        };
        let mut choice = Choice::new(
            Entry {
                path: path.into(),
                bytes: size,
                stamp,
            },
            CleanupKind::Dependency,
            self.root,
            self.days,
        );
        choice.title = Some(title);
        choice.reason = reason;
        Ok(choice)
    }
}
pub(super) fn choices(
    home: &Path,
    root: &Path,
    days: u16,
    eligible_only: bool,
) -> io::Result<Vec<Choice>> {
    let install = Install::open(home, root, days)?;
    let mut result = Vec::new();
    if eligible_only && !install.ignored {
        return Ok(result);
    }
    let mut add = |path: &Path| -> io::Result<()> {
        if !eligible_only || install.reference(path).is_ok() {
            let choice = install.choice(path)?;
            if !eligible_only || choice.reason.is_none() {
                result.push(choice);
            }
        }
        Ok(())
    };
    for entry in fs::read_dir(root)? {
        let e = entry?;
        let name = e.file_name();
        let s = name.to_string_lossy();
        if s.starts_with('.') {
            continue;
        }
        if s.starts_with('@') && e.file_type()?.is_dir() {
            for child in fs::read_dir(e.path())? {
                let child = child?;
                if child.file_type()?.is_dir() || child.file_type()?.is_symlink() {
                    add(&child.path())?;
                }
            }
        } else if e.file_type()?.is_dir() || e.file_type()?.is_symlink() {
            add(&e.path())?;
        }
    }
    result.sort_by(|a, b| {
        a.reason
            .is_some()
            .cmp(&b.reason.is_some())
            .then(b.bytes.cmp(&a.bytes))
            .then(a.path.cmp(&b.path))
    });
    Ok(result)
}
fn match_archive(package: &Path, archive: &Path) -> io::Result<()> {
    let fail = || invalid("состав или содержимое пакета отличается от локального архива");
    let compressed = disk::small_file(archive, CAP)?;
    let expected = archive
        .components()
        .rev()
        .take(3)
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>();
    if expected.into_iter().rev().collect::<String>()
        != format!("{:x}", Sha512::digest(&compressed))
    {
        return Err(fail());
    }
    let mut expected_dirs = BTreeSet::new();
    let mut files = BTreeMap::new();
    let mut total = 0u64;
    let mut tar = tar::Archive::new(GzDecoder::new(&compressed[..]).take(CAP + 1));
    for (index, entry) in tar.entries()?.enumerate() {
        if index >= 16000 {
            return Err(fail());
        }
        let mut e = entry?;
        let member = e.path()?.into_owned();
        let relative = member.strip_prefix("package").map_err(|_| fail())?;
        if relative
            .components()
            .any(|s| !matches!(s, Component::Normal(_)))
        {
            return Err(fail());
        }
        for dir in relative
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            expected_dirs.insert(dir.to_owned());
        }
        if e.header().entry_type().is_dir() {
            if !relative.as_os_str().is_empty() {
                expected_dirs.insert(relative.into());
            }
            continue;
        }
        if !e.header().entry_type().is_file() || relative.as_os_str().is_empty() {
            return Err(fail());
        }
        total = total
            .checked_add(e.size())
            .filter(|n| *n <= CAP)
            .ok_or_else(fail)?;
        let mut hash = Sha256::new();
        io::copy(&mut e, &mut hash)?;
        if files.insert(relative.to_owned(), hash.finalize()).is_some() {
            return Err(fail());
        }
    }
    if !files.contains_key(Path::new("package.json")) {
        return Err(fail());
    }
    for e in WalkDir::new(package)
        .min_depth(1)
        .follow_links(false)
        .same_file_system(true)
    {
        let e = e?;
        let relative = e.path().strip_prefix(package).map_err(|_| fail())?;
        if e.file_type().is_dir() && expected_dirs.remove(relative) {
            continue;
        }
        let expected = files.remove(relative).ok_or_else(fail)?;
        if !e.file_type().is_file() || e.metadata()?.len() > CAP {
            return Err(fail());
        }
        let mut hash = Sha256::new();
        io::copy(&mut fs::File::open(e.path())?.take(CAP + 1), &mut hash)?;
        if hash.finalize() != expected {
            return Err(fail());
        }
    }
    if !files.is_empty() || !expected_dirs.is_empty() {
        return Err(fail());
    }
    Ok(())
}
pub(super) fn recycle(
    home: &Path,
    root: &Path,
    days: u16,
    path: &Path,
    token: &str,
) -> io::Result<Outcome> {
    let install = Install::open(home, root, days)?;
    let choice = install.choice(path)?;
    if choice.reason.is_some() || choice.token != token {
        return Err(invalid("пакет изменился или проверка недоступна"));
    }
    let archive = install.reference(path)?;
    #[cfg(target_os = "macos")]
    {
        let project = root.parent().unwrap();
        crate::docker::check_mounts(&[path])?;
        let activity = crate::host::Activity::observe()?;
        if activity.uses(project) || install.choice(path)?.token != token {
            return Err(invalid("проект открыт процессом или пакет изменён"));
        }
        match_archive(path, &archive)?;
        Ok(Outcome {
            moved: vec![super::Transfer {
                source: path.into(),
                trash: super::mac_trash(path)?,
            }],
            stopped: None,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        match_archive(path, &archive)?;
        Err(invalid("перемещение доступно на macOS"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_proof_rejects_edited_extra_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let pkg = tmp.path().join("dependency");
        fs::create_dir(&pkg).unwrap();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            vec![],
            flate2::Compression::fast(),
        ));
        for (name, data) in [("package.json", "{}"), ("asset", "original")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, format!("package/{name}"), data.as_bytes())
                .unwrap();
            fs::write(pkg.join(name), data).unwrap();
        }
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let hash = format!("{:x}", Sha512::digest(&bytes));
        let dir = tmp.path().join(&hash[..2]).join(&hash[2..4]);
        fs::create_dir_all(&dir).unwrap();
        let archive = dir.join(&hash[4..]);
        fs::write(&archive, bytes).unwrap();
        assert!(match_archive(&pkg, &archive).is_ok());
        fs::write(pkg.join("asset"), "modified").unwrap();
        assert!(match_archive(&pkg, &archive).is_err());
        fs::write(pkg.join("asset"), "original").unwrap();
        fs::write(pkg.join("private"), "unique").unwrap();
        assert!(match_archive(&pkg, &archive).is_err());
        fs::remove_file(pkg.join("private")).unwrap();
        fs::remove_file(pkg.join("asset")).unwrap();
        assert!(match_archive(&pkg, &archive).is_err());
    }
}
