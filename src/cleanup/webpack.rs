use super::{Entry, metadata_stamp, old};
use crate::{disk, host::git};
use std::{fs, io, path::Path};

fn packs(root: &Path) -> io::Result<Vec<Entry>> {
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

fn rotation(path: &Path) -> Option<std::path::PathBuf> {
    let replacement = path.with_file_name(path.file_name()?.to_str()?.strip_suffix(".old")?);
    if disk::physical(&replacement)
        && disk::real_file(&replacement)
        && super::modified(&replacement)? >= super::modified(path)?
    {
        Some(replacement)
    } else {
        None
    }
}
#[cfg(any(target_os = "macos", test))]
pub(super) fn recheck(path: &Path) -> io::Result<String> {
    if path.extension().is_some_and(|s| s == "old") && rotation(path).is_none() {
        return Err(io::Error::other("Замена старого пакета webpack исчезла."));
    }
    metadata_stamp(path)
}
pub(super) fn candidates(root: &Path, cutoff: u64) -> io::Result<Vec<Entry>> {
    Ok(packs(root)?
        .into_iter()
        .filter(|e| {
            old(&e.path, cutoff)
                && (e.path.extension().is_none_or(|ext| ext != "old")
                    || rotation(&e.path).is_some())
        })
        .collect())
}
pub(super) fn generations(root: &Path, cutoff: u64, days: u16) -> io::Result<Vec<super::Choice>> {
    use crate::timeline::{Assessment, Status::*};
    Ok(packs(root)?.into_iter().map(|e| {
        let path = e.path.clone();
        let (state,reason) = if rotation(&path).is_some() {
            (Superseded,"Webpack оставил предыдущий файл .old. Рядом есть его более новая или одновременная замена.")
        } else if matches!(path.file_name().and_then(|n| n.to_str()), Some("index.pack" | "index.pack.gz")) {
            (Current,"Основной индекс webpack в этом профиле сборки.")
        } else {
            (Review,"По имени и возрасту файла нельзя определить, ссылается ли на него текущий индекс.")
        };
        let eligible = state == Superseded && old(&path,cutoff);
        super::Generation {note:Assessment::new(state,crate::timeline::changed(&path),reason), path, entry:Some(e), eligible}
            .choice(crate::model::CleanupKind::Webpack,root,days)
    }).collect())
}
