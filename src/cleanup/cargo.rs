use super::{Entry, metadata_stamp, modified, old, regular};
use crate::{disk, host::git, model::digest};
use std::{fs, io, path::Path};
fn err() -> io::Error {
    io::Error::other("не удалось подтвердить сигнатуру кэша Cargo")
}
fn validate(root: &Path) -> io::Result<()> {
    let project = root.parent().ok_or_else(err)?;
    if !disk::physical(root)
        || !root.ends_with("target")
        || !disk::real_file(&project.join("Cargo.toml"))
        || !disk::small_file(&root.join("CACHEDIR.TAG"), 4096)?
            .starts_with(b"Signature: 8a477f597d28d172789f06886806bc55")
        || !disk::real_file(&root.join(".rustc_info.json"))
    {
        return Err(err());
    }
    if !git(project, &["check-ignore", "-q", "--", "target/"])?.success()
        || !git(project, &["ls-files", "--cached", "-z", "--", "target/"])?
            .output()?
            .is_empty()
    {
        return Err(io::Error::other(
            "Git не подтвердил, что target игнорируется и не содержит отслеживаемых файлов",
        ));
    }
    Ok(())
}
fn segment(v: &str) -> bool {
    !v.is_empty()
        && v.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}
fn session_lock(path: &Path) -> Option<std::path::PathBuf> {
    let name = path.file_name()?.to_str()?;
    let parts: Vec<_> = name.split('-').collect();
    if parts.len() != 4
        || parts[0] != "s"
        || parts[3] == "working"
        || !parts[1..].iter().all(|v| segment(v))
    {
        return None;
    }
    Some(path.with_file_name(format!("s-{}-{}.lock", parts[1], parts[2])))
}
pub(super) fn session(path: &Path) -> io::Result<Entry> {
    if !disk::physical(path) || !session_lock(path).is_some_and(|p| disk::real_file(&p)) {
        return Err(err());
    }
    let mut marks = vec![metadata_stamp(path)?];
    let mut bytes = 0u64;
    for marker in ["dep-graph.bin", "query-cache.bin", "work-products.bin"] {
        regular(&path.join(marker))?;
    }
    for item in fs::read_dir(path)? {
        let e = item?;
        let name = e.file_name();
        let name = name.to_str().ok_or_else(err)?;
        let known = matches!(
            name,
            "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
        ) || name.strip_suffix(".o").is_some_and(segment)
            || name
                .strip_suffix(".rmeta")
                .is_some_and(|s| s == "metadata" || segment(s));
        if !e.file_type()?.is_file() || !known {
            return Err(err());
        }
        marks.push(format!("{name}:{}", metadata_stamp(&e.path())?));
        bytes = bytes.saturating_add(e.metadata()?.len());
    }
    marks.sort();
    Ok(Entry {
        path: path.into(),
        bytes,
        stamp: digest(marks.join("\n").as_bytes()),
    })
}
pub(super) fn candidates(root: &Path, cutoff: u64) -> io::Result<Vec<Entry>> {
    validate(root)?;
    let mut result = Vec::new();
    for profile in ["debug", "release"] {
        let inc = root.join(profile).join("incremental");
        if !disk::physical(&inc) {
            continue;
        }
        for unit in fs::read_dir(inc)? {
            let unit = unit?;
            if !unit.file_type()?.is_dir() {
                continue;
            }
            let mut sessions = Vec::new();
            let mut unfinished = false;
            for entry in fs::read_dir(unit.path())? {
                let e = entry?;
                if e.file_type()?.is_dir() {
                    if session_lock(&e.path()).is_none() {
                        unfinished = true;
                        break;
                    }
                    let Some(time) = modified(&e.path()) else {
                        unfinished = true;
                        break;
                    };
                    sessions.push((time, e.path()));
                }
            }
            if unfinished {
                continue;
            }
            let latest = sessions.iter().map(|(t, _)| *t).max();
            for (time, p) in sessions {
                if Some(time) != latest
                    && old(&p, cutoff)
                    && fs::read_dir(&p)?.all(|f| f.is_ok_and(|e| old(&e.path(), cutoff)))
                    && let Ok(e) = session(&p)
                {
                    result.push(e);
                }
            }
        }
    }
    Ok(result)
}
#[cfg(any(target_os = "macos", test))]
pub(super) fn locks(root: &Path, entries: &[Entry]) -> io::Result<Vec<fs::File>> {
    let mut paths = std::collections::BTreeSet::new();
    for e in entries {
        let path = e.path.strip_prefix(root).map_err(io::Error::other)?;
        let profile = path.iter().next().ok_or_else(err)?;
        paths.insert(root.join(profile).join(".cargo-lock"));
        paths.insert(session_lock(&e.path).ok_or_else(err)?);
    }
    let mut held = Vec::new();
    for p in paths {
        regular(&p)?;
        let f = fs::File::open(p)?;
        f.try_lock()
            .map_err(|_| io::Error::other("кэш занят сборкой"))?;
        held.push(f);
    }
    validate(root)?;
    Ok(held)
}
