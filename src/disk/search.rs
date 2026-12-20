//! The macOS search for files: the directories are read in bulk on all cores, as for sizes.
//! It has to find what `portable::files` finds and to give each file the same place in the
//! order, so that a caller who keeps the first of several names keeps the same one.
use super::{
    Listed,
    bulk::{VDIR, VREG, list, run},
};
use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Task {
    dir: PathBuf,
    /// Of the root this directory was reached from: the walk stays on it.
    device: u64,
    /// The place of the directory itself.
    order: Vec<usize>,
}

pub(super) fn files(
    roots: &[PathBuf],
    cap: usize,
    least: u64,
    descend: impl Fn(&Path) -> bool + Sync,
    found: impl Fn(Listed) + Sync,
) -> bool {
    let entries = AtomicUsize::new(0);
    let mut tasks = Vec::new();
    for (index, root) in roots.iter().enumerate() {
        // walkdir takes the device of what a root leads to, and walks a root that is a link
        // to a folder. Below the roots no link is followed.
        let (Ok(real), Ok(meta)) = (fs::metadata(root), fs::symlink_metadata(root)) else {
            continue;
        };
        entries.fetch_add(1, Relaxed);
        if real.is_dir() {
            tasks.push(Task {
                dir: root.clone(),
                device: real.dev(),
                order: vec![index],
            });
        } else if let Some(file) = Listed::of(root.clone(), &meta, vec![index], least) {
            found(file);
        }
    }
    run(tasks, |task, buffer| {
        let mut below = Vec::new();
        // The cap is checked between directories: a walk passes it by the one it is in.
        if entries.load(Relaxed) > cap {
            return below;
        }
        let mut index = 0;
        list(
            &task.dir,
            true,
            buffer,
            || false,
            |name, facts| {
                let place = index;
                index += 1;
                let path = || task.dir.join(OsStr::from_bytes(name));
                let order = || [task.order.as_slice(), &[place]].concat();
                let folder = match facts {
                    Some(facts) if facts.kind == VDIR => true,
                    Some(facts) if facts.kind == VREG && facts.bytes >= least => {
                        return found(Listed {
                            path: path(),
                            bytes: facts.bytes,
                            length: facts.length,
                            device: task.device,
                            node: facts.node,
                            order: order(),
                        });
                    }
                    Some(_) => return,
                    // The way walkdir asks: lstat for the entry, stat to stay on the device.
                    None => match fs::symlink_metadata(path()) {
                        Ok(meta) if meta.is_dir() => {
                            fs::metadata(path()).is_ok_and(|real| real.dev() == task.device)
                        }
                        Ok(meta) => {
                            if let Some(file) = Listed::of(path(), &meta, order(), least) {
                                found(file);
                            }
                            return;
                        }
                        Err(_) => return,
                    },
                };
                if folder && descend(&path()) {
                    below.push(Task {
                        dir: path(),
                        device: task.device,
                        order: order(),
                    });
                }
            },
        );
        entries.fetch_add(index, Relaxed);
        below
    });
    entries.load(Relaxed) > cap
}
