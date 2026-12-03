use super::{Entry, metadata_stamp, old};
use crate::{disk, host::git};
use std::{fs, io, path::Path};

pub(super) fn candidates(root: &Path, cutoff: u64) -> io::Result<Vec<Entry>> {
    let project = root
        .parent()
        .filter(|p| root.ends_with(".next") && disk::real_file(&p.join("package.json")))
        .ok_or_else(|| io::Error::other("не подтверждена папка сборки Next.js"))?;
    let cache = root.join("cache/webpack");
    if !cache.exists() {
        return Ok(vec![]);
    }
    if !disk::physical(&cache)
        || !git(
            project,
            &["check-ignore", "-q", "--", ".next/cache/webpack/"],
        )?
        .success()
        || !git(project, &["ls-files", "-z", "--", ".next/cache/webpack/"])?
            .output()?
            .is_empty()
    {
        return Err(io::Error::other(
            "Git не подтвердил игнорируемый кэш webpack",
        ));
    }
    let mut entries = Vec::new();
    for dir in fs::read_dir(cache)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir()
            || !matches!(
                dir.file_name().to_str(),
                Some(
                    "client-production"
                        | "client-development"
                        | "server-production"
                        | "server-development"
                        | "edge-server-production"
                        | "edge-server-development"
                )
            )
        {
            continue;
        }
        for file in fs::read_dir(dir.path())? {
            let file = file?;
            let name = file.file_name();
            let stem = name
                .to_str()
                .unwrap_or("")
                .trim_end_matches(".old")
                .trim_end_matches(".gz");
            if !stem.strip_suffix(".pack").is_some_and(|s| {
                s == "index" || (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            }) || !file.file_type()?.is_file()
                || !old(&file.path(), cutoff)
            {
                continue;
            }
            entries.push(Entry {
                path: file.path(),
                bytes: file.metadata()?.len(),
                stamp: metadata_stamp(&file.path())?,
            });
        }
    }
    Ok(entries)
}
