//! The walkdir walk. Outside macOS it is the only one; on macOS it is the reference that the
//! bulk walk is tested against and hands a group to when the order of the entries matters.
#[cfg(unix)]
use std::collections::HashSet;
use std::{fs, path::Path};
use walkdir::WalkDir;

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
pub(super) fn measure_group<'a>(
    outer: &Path,
    members: &[&'a Path],
    cap: usize,
) -> Vec<(&'a Path, (u64, bool))> {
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
        if count >= cap {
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
