//! What lies inside a cache or a log that keeps it from being deleted for good: a Git
//! repository, an IDE's local history, a folder with a protected name, or more than one bounded
//! walk could look at. Tool caches are not walked: they hold clones by design.
use super::names;
use crate::disk;
use std::path::Path;
use walkdir::WalkDir;

/// How deep the walk looks.
const DEPTH: usize = 5;
/// How many entries it looks at. The largest browser cache on a developer's Mac had about
/// 87,000 entries within five levels; a folder the walk cannot finish is held.
const BUDGET: usize = 250_000;

pub(super) const GIT: &str = "Внутри лежит репозиторий Git: его коммиты пропали бы безвозвратно.";
pub(super) const BIG: &str = "Папка слишком велика, чтобы проверить, нет ли внутри репозитория.";

/// Why the object stays, from what lies inside it.
pub(super) fn guard(path: &Path) -> Option<String> {
    walk(path, BUDGET)
}

pub(super) fn walk(path: &Path, budget: usize) -> Option<String> {
    let mut entries = WalkDir::new(path)
        .follow_root_links(false)
        .min_depth(1)
        .max_depth(DEPTH)
        .same_file_system(true)
        .into_iter();
    let mut seen = 0;
    for item in entries.by_ref() {
        seen += 1;
        if seen > budget {
            return Some(BIG.into());
        }
        // What cannot be read cannot be deleted either: it stays and the receipt names it.
        let Ok(entry) = item else { continue };
        let name = entry.file_name();
        if name == ".git" {
            return Some(GIT.into());
        }
        if !entry.file_type().is_dir() {
            continue;
        }
        if name.eq_ignore_ascii_case("LocalHistory") {
            return Some(names::IDE.into());
        }
        if disk::preserved(Path::new(name)) {
            let name = name.to_string_lossy();
            return Some(format!("Внутри лежит папка с защищённым именем: {name}."));
        }
    }
    None
}
