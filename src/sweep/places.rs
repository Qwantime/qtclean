//! Where each group of the sweep looks. These few folders under the home are the only places the
//! sweep ever takes anything from: an object is always one of them, an entry directly inside
//! one, or a finding of the inventory that the built-in catalog itself would have made.
use super::names;
use crate::{
    catalog::Catalog,
    model::{Group, Verdict},
    scope::{Row, Snapshot},
};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Tools,
    Apps,
    Browsers,
    Logs,
    Xcode,
    /// Docker's build cache: one object, without a path.
    Docker,
    Installers,
    Downloads,
    Mail,
    Screenshots,
    Trash,
}
/// The groups in the order the board shows them.
pub(super) const ALL: [Kind; 11] = [
    Kind::Tools,
    Kind::Apps,
    Kind::Browsers,
    Kind::Logs,
    Kind::Xcode,
    Kind::Docker,
    Kind::Installers,
    Kind::Downloads,
    Kind::Mail,
    Kind::Screenshots,
    Kind::Trash,
];

/// What happens to a taken row.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Way {
    /// Gone at once: the contents of a folder, or a file.
    Delete,
    /// To the Finder Trash, with its receipt.
    Trash,
    /// The entries of the Trash, gone for good.
    Empty,
}

/// The rules of Xcode's own caches. `simulator-caches` is also rebuildable: it is shown here
/// and not among the tools.
const XCODE: [&str; 2] = ["derived", "simulator-caches"];

impl Kind {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Apps => "apps",
            Self::Browsers => "browsers",
            Self::Logs => "logs",
            Self::Xcode => "xcode",
            Self::Docker => "docker",
            Self::Installers => "installers",
            Self::Downloads => "downloads",
            Self::Mail => "mail",
            Self::Screenshots => "screenshots",
            Self::Trash => "trash",
        }
    }
    pub(super) fn way(self) -> Way {
        match self {
            Self::Tools | Self::Apps | Self::Browsers | Self::Logs | Self::Xcode | Self::Docker => {
                Way::Delete
            }
            Self::Installers | Self::Downloads | Self::Mail | Self::Screenshots => Way::Trash,
            Self::Trash => Way::Empty,
        }
    }
    /// The groups this system offers. Elsewhere than on macOS only the caches the inventory
    /// found are known places.
    pub(super) fn offered() -> &'static [Kind] {
        if cfg!(target_os = "macos") {
            &ALL
        } else {
            &ALL[..1]
        }
    }
    /// Rows are findings of the inventory, checked against the built-in catalog.
    pub(super) fn of_findings(self) -> bool {
        matches!(self, Self::Tools | Self::Xcode)
    }
    /// Caches and logs the catalog knows nothing about.
    pub(super) fn of_caches(self) -> bool {
        matches!(self, Self::Apps | Self::Browsers | Self::Logs)
    }
    /// The owner's own files, which go to the Trash.
    pub(super) fn of_owner(self) -> bool {
        self.way() == Way::Trash
    }
    /// Whether a free row is part of the default selection.
    pub(super) fn smart(self, name: &str) -> bool {
        match self {
            Self::Tools | Self::Logs | Self::Xcode => true,
            Self::Apps => !names::apple(name) && names::care(name).is_none(),
            _ => false,
        }
    }
    /// Whether a finding of the inventory is a row of this group: a home rule of the catalog
    /// built into the engine, at exactly the path that rule names. The report only says that
    /// the object was found; what it is comes from the catalog.
    pub(super) fn finds(self, row: &Row, home: &Path, catalog: &Catalog) -> bool {
        let Some(path) = row.path.as_deref() else {
            return false;
        };
        let Some(verdict) = catalog.home_rule(&row.rule, home, path) else {
            return false;
        };
        let xcode = XCODE.contains(&row.rule.as_str());
        match self {
            Self::Xcode => xcode,
            Self::Tools => {
                !xcode
                    && verdict == Verdict::Rebuildable
                    && row.action.is_none()
                    && !matches!(row.group, Some(Group::Docker | Group::Worktrees))
            }
            _ => false,
        }
    }
}

/// The inventory keeps this object out of the group: it protects it, or, for what is deleted
/// for good, a finding names it or something inside it and the object is left to that finding.
pub(super) fn left_to_inventory(snapshot: &Snapshot, kind: Kind, path: &Path) -> bool {
    let named = || snapshot.names_within(path);
    snapshot.protects(path) || ((kind.of_caches() || kind == Kind::Trash) && named())
}
/// Why a cache or a log stays, from what lies inside it.
pub(super) fn guarded(kind: Kind, path: &Path) -> Option<String> {
    kind.of_caches()
        .then(|| super::inside::guard(path))
        .flatten()
}

/// A folder the sweep looks in: its entries are rows, or the folder itself is one.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Place {
    Entries(PathBuf),
    /// The folder is the object, shown under this name.
    Itself(PathBuf, &'static str),
}
impl Place {
    pub(super) fn dir(&self) -> &Path {
        match self {
            Self::Entries(dir) | Self::Itself(dir, _) => dir,
        }
    }
    /// The object is this place, or directly inside it, as the place offers it.
    pub(super) fn holds(&self, path: &Path) -> bool {
        match self {
            Self::Entries(dir) => path.parent() == Some(dir.as_path()),
            Self::Itself(dir, _) => path == dir,
        }
    }
}

/// Every place, found from the home folder alone.
pub(super) struct Places {
    home: PathBuf,
    shots: PathBuf,
}
impl Places {
    /// A `silent` look does not resolve a screenshot location that lies where macOS asks.
    pub(super) fn new(home: &Path, silent: bool) -> Self {
        let said = screencapture(home);
        Self {
            home: home.to_path_buf(),
            shots: screenshot_folder(home, said.as_deref(), silent, &crate::disk::physical),
        }
    }
    fn caches(&self) -> PathBuf {
        self.home.join("Library/Caches")
    }
    /// Chrome and Android Studio share this folder, so its entries are rows of their own.
    pub(super) fn google(&self) -> PathBuf {
        self.caches().join("Google")
    }
    pub(super) fn of(&self, kind: Kind) -> Vec<Place> {
        let at = |inside: &str| self.home.join(inside);
        let caches = || vec![Place::Entries(self.caches()), Place::Entries(self.google())];
        match kind {
            Kind::Tools | Kind::Xcode | Kind::Docker => vec![],
            Kind::Apps => caches(),
            Kind::Browsers => {
                let safari = at("Library/Containers/com.apple.Safari/Data/Library/Caches");
                [caches(), vec![Place::Itself(safari, "com.apple.Safari")]].concat()
            }
            Kind::Logs => vec![Place::Entries(at("Library/Logs"))],
            Kind::Installers => vec![
                Place::Entries(at("Downloads")),
                Place::Entries(at("Desktop")),
            ],
            Kind::Downloads => vec![Place::Entries(at("Downloads"))],
            Kind::Mail => vec![Place::Entries(at(
                "Library/Containers/com.apple.mail/Data/Library/Mail Downloads",
            ))],
            Kind::Screenshots => vec![Place::Entries(self.shots.clone())],
            Kind::Trash => vec![Place::Itself(at(".Trash"), ".Trash")],
        }
    }
}

/// The places of the home that macOS guards, by how it guards them from a process without Full
/// Disk Access. This is the one list of them; a quiet sweep reads by it.
///
/// - It asks the owner, in a dialog, the first time such a process reads: the Desktop, Documents
///   and Downloads folders, and the folders of other applications under `Library/Containers`
///   and `Library/Group Containers` (Safari's caches, Mail's attachments). A quiet sweep
///   without that access never reads them: their groups and rows come back unasked.
/// - It refuses silently: the Trash, Mail's own `Library/Mail`, Safari's `Library/Safari` and
///   the like. Of these the sweep reads only the Trash, and listing it is how it tells whether
///   it has the access. A refused place comes back denied, as any place that cannot be read.
/// - Everything else the sweep reads, `Library/Caches` and `Library/Logs` among it, is open.
const ASKING: [&str; 5] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Library/Containers",
    "Library/Group Containers",
];
/// macOS would ask the owner before this path is read.
pub(super) fn asks(home: &Path, path: &Path) -> bool {
    ASKING
        .iter()
        .any(|place| path.starts_with(home.join(place)))
}
/// The engine may read everything: macOS lists the Trash only to a process with Full Disk
/// Access, refuses it silently to any other, and asks nothing.
pub(super) fn full_access(home: &Path) -> bool {
    std::fs::read_dir(home.join(".Trash")).is_ok()
}

/// Where macOS saves screenshots, as the preferences file of this home says. The file is read
/// itself rather than asked of `defaults`, which answers for the logged-in owner whatever the
/// home is.
fn screencapture(home: &Path) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let file = home.join("Library/Preferences/com.apple.screencapture.plist");
    let args = ["-extract", "location", "raw", "-o", "-", file.to_str()?];
    let reply = crate::host::command("plutil", &args, None, 5, 64 * 1024).ok()?;
    String::from_utf8(reply.output().ok()?).ok()
}
/// The folder of screenshots: the one `said`, when it lies inside the home and is a real
/// folder there; else the desktop. A silent look does not resolve one that lies where macOS
/// asks: resolving it would read inside that folder, so it is left as said, and unread.
pub(super) fn screenshot_folder(
    home: &Path,
    said: Option<&str>,
    silent: bool,
    physical: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    let desktop = home.join("Desktop");
    let Some(said) = said else { return desktop };
    let said = said.trim().trim_end_matches('/');
    let folder = match said.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(said),
    };
    let inside = folder
        .strip_prefix(home)
        .is_ok_and(|r| r.iter().next().is_some());
    if !inside {
        return desktop;
    }
    if silent && asks(home, &folder) {
        return folder;
    }
    if physical(&folder) { folder } else { desktop }
}
