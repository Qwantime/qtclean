//! The walkdir walk. Outside macOS it is the only one; on macOS it is the reference that the
//! bulk walk is tested against and hands a group to when the order of the entries matters.
use super::{Bounds, Measured};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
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
#[cfg(any(test, not(target_os = "macos")))]
pub(super) fn measure_group<'a>(
    outer: &Path,
    members: &[&'a Path],
    cap: usize,
) -> Vec<(&'a Path, (u64, bool))> {
    walk(outer, members, cap, &Bounds::default()).0
}
/// `measure_group` within `bounds`, or `None` when the walk had not ended by their moment.
#[cfg(any(test, not(target_os = "macos")))]
pub(super) fn measure_within<'a>(
    outer: &Path,
    members: &[&'a Path],
    cap: usize,
    bounds: &Bounds,
) -> Option<Measured<'a>> {
    let (sizes, late) = walk(outer, members, cap, bounds);
    (!late).then_some(sizes)
}
/// The walk of `measure_group`, and whether it stopped short at the moment of `bounds` or once
/// they spared it: then the sizes are what it counted by then.
pub(super) fn walk<'a>(
    outer: &Path,
    members: &[&'a Path],
    cap: usize,
    bounds: &Bounds,
) -> (Measured<'a>, bool) {
    use std::collections::HashMap;
    let index: HashMap<_, _> = members.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut usage: Vec<Option<Usage>> = (0..members.len()).map(|_| None).collect();
    let mut active: Vec<(usize, usize)> = Vec::new();
    let mut late = false;
    let skipped: HashSet<&Path> = bounds.skipped.iter().map(PathBuf::as_path).collect();
    for (count, item) in WalkDir::new(outer)
        .follow_root_links(false)
        .same_file_system(true)
        .into_iter()
        .filter_entry(|entry| !skipped.contains(entry.path()))
        .enumerate()
    {
        if count >= cap {
            for u in usage.iter_mut().flatten() {
                u.observe(None);
            }
            break;
        }
        if bounds.until.is_some_and(|until| Instant::now() >= until) {
            late = true;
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
        // Whether the group is still needed is asked once a folder.
        if entry.file_type().is_dir() && bounds.spared.is_some_and(|spared| spared(outer)) {
            late = true;
            break;
        }
        let depth = entry.depth();
        while active.last().is_some_and(|(d, _)| *d >= depth) {
            active.pop();
        }
        if let Some(&idx) = index.get(entry.path()) {
            usage[idx] = Some(Usage::default());
            active.push((depth, idx));
        }
        match fs::symlink_metadata(entry.path()) {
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
    let sizes = members.iter().copied().zip(
        usage
            .into_iter()
            .map(|u| u.map_or((0, true), Usage::finish)),
    );
    (sizes.collect(), late)
}

/// The contract of `super::files`, read one folder after another.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
pub(super) fn files(
    roots: &[std::path::PathBuf],
    cap: usize,
    least: u64,
    descend: impl Fn(&Path) -> bool,
    found: impl Fn(super::Listed),
) -> bool {
    let mut walked = 0;
    for root in roots {
        let mut walk = WalkDir::new(root).same_file_system(true).into_iter();
        while let Some(entry) = walk.next() {
            let Ok(entry) = entry else { continue };
            walked += 1;
            if walked > cap {
                return true;
            }
            if entry.file_type().is_dir() {
                if entry.depth() > 0 && !descend(entry.path()) {
                    walk.skip_current_dir();
                }
            } else if entry.file_type().is_file()
                && let Ok(meta) = fs::symlink_metadata(entry.path())
                && let Some(file) = super::Listed::of(entry.into_path(), &meta, vec![walked], least)
            {
                found(file);
            }
        }
    }
    false
}
