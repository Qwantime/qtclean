#[cfg(unix)]
use std::collections::HashSet;
use std::{fs, io, path::Path};
use walkdir::WalkDir;

pub fn physical(path: &Path) -> bool {
    path.is_absolute() && path.canonicalize().is_ok_and(|p| p == path)
}
pub fn preserved(path: &Path) -> bool {
    path.iter().any(|segment| {
        segment.to_str().is_some_and(|s| {
            [
                "backups",
                "backup",
                "recovery",
                "disaster-recovery",
                "local-backups",
                ".migration-private",
                ".trash",
                ".trashes",
                ".git",
            ]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
        })
    })
}
pub fn real_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

#[derive(Default)]
struct Usage {
    bytes: u64,
    partial: bool,
    #[cfg(unix)]
    links: HashSet<(u64, u64)>,
}
impl Usage {
    fn finish(self) -> (u64, bool) {
        (self.bytes, self.partial)
    }
    fn observe(&mut self, meta: Option<&fs::Metadata>) {
        let Some(m) = meta else {
            self.partial = true;
            return;
        };

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if m.is_file() && m.nlink() > 1 && !self.links.insert((m.dev(), m.ino())) {
                return;
            }
            self.bytes = self.bytes.saturating_add(m.blocks().saturating_mul(512));
        }
        #[cfg(not(unix))]
        {
            self.bytes = self.bytes.saturating_add(m.len());
        }
    }
}
/// Traverse overlapping findings once. Each row counts a hard link once within its own boundary.
pub fn measure_group<'a>(outer: &Path, members: &[&'a Path]) -> Vec<(&'a Path, (u64, bool))> {
    use std::collections::HashMap;
    let index: HashMap<_, _> = members.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut usage: Vec<Option<Usage>> = (0..members.len()).map(|_| None).collect();
    let mut active: Vec<(usize, usize)> = Vec::new();
    for (count, item) in WalkDir::new(outer)
        .follow_root_links(false)
        .same_file_system(true)
        .into_iter()
        .enumerate()
    {
        if count >= 2_000_000 {
            for u in usage.iter_mut().flatten() {
                u.observe(None);
            }
            break;
        }
        let entry = match item {
            Ok(e) => e,
            Err(error) => {
                for (i, member) in members.iter().enumerate() {
                    if error.path().is_none_or(|p| p.starts_with(member))
                        && let Some(u) = &mut usage[i]
                    {
                        u.observe(None);
                    }
                }
                continue;
            }
        };
        let depth = entry.depth();
        while active.last().is_some_and(|(d, _)| *d >= depth) {
            active.pop();
        }
        if let Some(&idx) = index.get(entry.path()) {
            usage[idx] = Some(Usage::default());
            active.push((depth, idx));
        }
        match entry.metadata() {
            Ok(meta) => {
                for &(_, idx) in &active {
                    usage[idx].as_mut().unwrap().observe(Some(&meta));
                }
            }
            Err(_) => {
                for &(_, idx) in &active {
                    usage[idx].as_mut().unwrap().observe(None);
                }
            }
        }
    }
    members
        .iter()
        .copied()
        .zip(
            usage
                .into_iter()
                .map(|u| u.map_or((0, true), Usage::finish)),
        )
        .collect()
}

pub fn small_file(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    if !real_file(path) {
        return Err(io::Error::other("ожидался обычный файл"));
    }
    let mut data = Vec::new();
    fs::File::open(path)?.take(cap + 1).read_to_end(&mut data)?;
    if data.len() as u64 > cap {
        return Err(io::Error::other("слишком большой файл"));
    }
    Ok(data)
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn nested_findings_count_hard_links_once_per_boundary() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        let file = root.join("a");
        fs::write(&file, vec![1u8; 65536]).unwrap();
        fs::hard_link(&file, sub.join("b")).unwrap();
        let usage = measure_group(root, &[root, &sub]);
        let size = fs::metadata(&file).unwrap().blocks() * 512;
        let folder = fs::metadata(&sub).unwrap().blocks() * 512;
        assert_eq!(
            usage[0].1,
            (
                fs::metadata(root).unwrap().blocks() * 512 + folder + size,
                false
            )
        );
        assert_eq!(usage[1].1, (folder + size, false));
    }
}
