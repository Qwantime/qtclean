//! Looking: each place is listed and measured once, and every object in it is decided.
use super::{
    Cause, Denial, Group, Row,
    docker::{self, Cache, Probe},
    names::{self, Care},
    places::{self, ALL, Kind, Place, Places},
    remove::{Seen, same_volume},
};
use crate::{catalog::Catalog, disk, host::Activity, owner::Checks, scope::Snapshot};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub(super) const DENIED: &str =
    "macOS не дал прочитать эту папку. Включите QtClean в «Полном доступе к диску».";
/// A folder closed by its own rights, which Full Disk Access does not open.
const LOCKED: &str = "Права доступа этой папки не дают её прочитать.";

/// The order in which groups claim objects: a screenshot saved to the downloads is a
/// screenshot, an installer on the desktop is an installer.
const CLAIMS: [Kind; 11] = [
    Kind::Tools,
    Kind::Apps,
    Kind::Browsers,
    Kind::Logs,
    Kind::Xcode,
    Kind::Docker,
    Kind::Installers,
    Kind::Screenshots,
    Kind::Downloads,
    Kind::Mail,
    Kind::Trash,
];

/// One object of a place, as the listing and the measure saw it.
struct Found {
    path: PathBuf,
    name: String,
    bytes: u64,
    link: bool,
    folder: bool,
    /// Why the object itself cannot be read.
    unreadable: Option<String>,
    /// For a place that is itself the object, the entries in it.
    seen: Vec<Seen>,
}
/// What a place holds, or why it could not be read.
type Listing = Result<Vec<Found>, Denial>;

/// Why a place could not be read. macOS's privacy protection answers EPERM («Operation not
/// permitted»); a folder's own rights answer EACCES («Permission denied»), and Full Disk Access
/// would not open those.
pub(super) fn refusal(error: io::Error) -> Denial {
    match error.raw_os_error() {
        Some(libc::EPERM) => Denial::new(Cause::Privacy, DENIED),
        Some(libc::EACCES) => Denial::new(Cause::Other, LOCKED),
        _ => Denial::new(
            Cause::Other,
            format!("Папку не удалось прочитать: {error}."),
        ),
    }
}

pub(super) struct Look<'a> {
    home: &'a Path,
    snapshot: &'a Snapshot,
    places: &'a Places,
    catalog: &'a Catalog,
    activity: Result<Activity, String>,
    checks: Result<Checks<'a>, String>,
    mounted: OnceLock<Result<Vec<(u64, u64)>, String>>,
    /// Places macOS would ask the owner about are left unread.
    silent: bool,
    /// How Docker is asked about its build cache, and what it said in the last board.
    docker: Probe,
    cache: OnceLock<Cache>,
}
impl<'a> Look<'a> {
    /// A `silent` look leaves unread what macOS would ask the owner about.
    pub(super) fn new(
        home: &'a Path,
        snapshot: &'a Snapshot,
        places: &'a Places,
        catalog: &'a Catalog,
        activity: Result<Activity, String>,
        silent: bool,
    ) -> Self {
        let checks = activity.clone().and_then(|seen| {
            Checks::new(snapshot, home, seen).map_err(|e| format!("Проверки владельца: {e}."))
        });
        Self {
            home,
            snapshot,
            places,
            catalog,
            activity,
            checks,
            mounted: OnceLock::new(),
            silent,
            docker: Probe::default(),
            cache: OnceLock::new(),
        }
    }
    /// Asks Docker with this probe instead of the `docker` on this Mac.
    pub(super) fn with_docker(mut self, probe: Probe) -> Self {
        self.docker = probe;
        self
    }
    /// What Docker said in the board, once it was made.
    pub(super) fn cache(&self) -> Option<&Cache> {
        self.cache.get()
    }
    /// A place this look leaves unread.
    fn spares(&self, path: &Path) -> bool {
        self.silent && places::asks(self.home, path)
    }
    /// Every group this system offers, in the board's order. `done` hears of each group as
    /// soon as it is complete.
    pub(super) fn board(&self, done: &mut dyn FnMut(&Group)) -> Vec<Group> {
        let mut seen = HashMap::new();
        let mut claimed = HashSet::new();
        let mut groups = Vec::new();
        // Docker is asked beside the other groups: it is waited for only at its own turn.
        let offered = Kind::offered().contains(&Kind::Docker);
        let mut pending = offered.then(|| self.docker.start(self.home));
        for kind in CLAIMS.into_iter().filter(|k| Kind::offered().contains(k)) {
            let group = if kind == Kind::Docker {
                let cache = pending.take().map_or(Cache::Absent, |p| p.wait());
                let group = docker::group(&cache);
                let _ = self.cache.set(cache);
                match group {
                    Some(group) => group,
                    None => continue,
                }
            } else if kind.of_findings() {
                Group::new(kind, self.findings(kind, &claimed), None)
            } else {
                self.entries(kind, &mut seen, &claimed)
            };
            group.claim(&mut claimed);
            done(&group);
            groups.push(group);
        }
        groups.sort_by_key(|group| ALL.iter().position(|kind| *kind == group.id));
        groups
    }

    fn findings(&self, kind: Kind, claimed: &HashSet<PathBuf>) -> Vec<Row> {
        let found = self
            .snapshot
            .found(|row| kind.finds(row, self.home, self.catalog));
        let (spared, mut paths): (Vec<&Path>, Vec<&Path>) = found
            .filter(|path| !claimed.contains(*path) && !self.snapshot.protects(path))
            .partition(|path| self.spares(path));
        // A finding that is gone since the inventory is no row.
        paths.retain(|path| fs::symlink_metadata(path).is_ok());
        paths.sort();
        paths.dedup();
        let singles: Vec<[&Path; 1]> = paths.iter().map(|path| [*path]).collect();
        let walks: Vec<(&Path, &[&Path])> = paths
            .iter()
            .zip(&singles)
            .map(|(p, s)| (*p, &s[..]))
            .collect();
        let measured = disk::measure(&walks);
        let held = crate::host::each(&measured, |(path, _)| match &self.checks {
            Ok(checks) => checks.keeps(path),
            Err(error) => Some(error.clone()),
        });
        let rows = measured.into_iter().zip(held);
        let named = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into()
        };
        let mut found: Vec<Row> = rows
            .map(|((path, (bytes, _)), held)| {
                Row::new(kind, named(path), path.to_path_buf(), bytes, held)
            })
            .collect();
        found.extend(
            (spared.iter()).map(|path| Row::unasked(kind, named(path), path.to_path_buf())),
        );
        found
    }

    fn entries(
        &self,
        kind: Kind,
        seen: &mut HashMap<Place, Listing>,
        claimed: &HashSet<PathBuf>,
    ) -> Group {
        let (spared, wanted): (Vec<Place>, Vec<Place>) =
            (self.places.of(kind).into_iter()).partition(|place| self.spares(place.dir()));
        if wanted.is_empty() && !spared.is_empty() {
            return Group::unasked(kind);
        }
        for place in &wanted {
            seen.entry(place.clone())
                .or_insert_with(|| self.list(place));
        }
        // `Google` that cannot be listed entry by entry is one held row of the applications.
        let google = self.places.google();
        let unlisted = match seen.get(&Place::Entries(google.clone())) {
            Some(Err(denial)) => Some(denial.said()),
            _ => None,
        };
        let mut taken = Vec::new();
        let mut denied = None;
        for place in &wanted {
            match &seen[place] {
                Err(_) if place.dir() == google => {}
                Err(denial) => denied = Some(denial.clone()),
                Ok(found) => taken.extend(found.iter().filter(|f| {
                    !claimed.contains(&f.path)
                        && (self.belongs(kind, place, f)
                            || (kind == Kind::Apps && f.path == google && unlisted.is_some()))
                        && !places::left_to_inventory(self.snapshot, kind, &f.path)
                })),
            }
        }
        let held = crate::host::each(&taken, |found| match unlisted {
            Some(reason) if found.path == google => Some(reason.to_owned()),
            _ => self.held(kind, found),
        });
        let rows = taken.into_iter().zip(held).map(|(found, held)| {
            let name = match kind {
                Kind::Trash => found.seen.len().to_string(),
                _ => found.name.clone(),
            };
            let row = Row::new(kind, name, found.path.clone(), found.bytes, held);
            let bundle = (kind.of_caches() && found.folder).then(|| {
                let in_google = found.path.parent() == Some(google.as_path());
                names::bundle(&found.name, in_google)
            });
            row.holding(kind, found.seen.clone())
                .of_bundle(bundle.flatten())
        });
        // A place left unread that is itself the object is a row of its own.
        let spared = spared.into_iter().filter_map(|place| match place {
            Place::Itself(dir, label) => {
                let bundle = kind.of_caches().then(|| names::bundle(label, false));
                Some(Row::unasked(kind, label.to_owned(), dir).of_bundle(bundle.flatten()))
            }
            Place::Entries(_) => None,
        });
        Group::new(kind, rows.chain(spared).collect(), denied)
    }

    /// The objects of a place with their sizes, measured in one walk. A place that cannot be
    /// read is never reported as empty; one that is not there holds nothing.
    fn list(&self, place: &Place) -> Listing {
        let dir = place.dir();
        match fs::symlink_metadata(dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(refusal(error)),
            Ok(meta) if meta.is_symlink() || !disk::physical(dir) => {
                let said = "Папка ведёт по ссылке в другое место. QtClean её не трогает.";
                return Err(Denial::new(Cause::Link, said));
            }
            Ok(meta) if !meta.is_dir() => {
                let said = "На месте папки лежит файл. QtClean его не трогает.";
                return Err(Denial::new(Cause::File, said));
            }
            Ok(_) if !same_volume(self.home, dir) => {
                let said = "Папка на другом томе. QtClean её не трогает.";
                return Err(Denial::new(Cause::Volume, said));
            }
            Ok(_) => {}
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir).map_err(refusal)? {
            entries.push(entry.map_err(refusal)?.path());
        }
        let itself = matches!(place, Place::Itself(..));
        let mut members: Vec<&Path> = entries.iter().map(PathBuf::as_path).collect();
        if itself {
            members.push(dir);
        }
        let sizes: HashMap<&Path, u64> = disk::measure_group(dir, &members)
            .into_iter()
            .map(|(path, (bytes, _))| (path, bytes))
            .collect();
        let size = |path: &Path| sizes.get(path).copied().unwrap_or_default();
        if let Place::Itself(_, label) = place {
            // What is inside, as it is now: the Trash is emptied of exactly these.
            let seen = entries.iter().filter_map(|path| {
                let meta = fs::symlink_metadata(path).ok()?;
                Some(Seen {
                    name: path.file_name()?.to_owned(),
                    device: meta.dev(),
                    node: meta.ino(),
                    changed: (meta.ctime(), meta.ctime_nsec()),
                    bytes: size(path),
                })
            });
            return Ok(vec![Found {
                path: dir.to_path_buf(),
                name: (*label).to_owned(),
                bytes: size(dir),
                link: false,
                folder: true,
                unreadable: None,
                seen: seen.collect(),
            }]);
        }
        let found = entries.iter().filter_map(|path| {
            // A name that is not UTF-8 cannot be told to the board; macOS has none.
            let name = path.file_name()?.to_str()?.to_owned();
            // An entry can disappear while the place is being measured.
            let meta = fs::symlink_metadata(path).ok()?;
            let (link, folder) = (meta.is_symlink(), meta.is_dir());
            let unreadable = (folder && !link)
                .then(|| fs::read_dir(path).err().map(|e| refusal(e).said))
                .flatten();
            Some(Found {
                bytes: size(path),
                path: path.clone(),
                name,
                link,
                folder,
                unreadable,
                seen: vec![],
            })
        });
        Ok(found.collect())
    }

    fn belongs(&self, kind: Kind, place: &Place, found: &Found) -> bool {
        let google = self.places.google();
        // `Google` itself is listed entry by entry.
        let expanded = found.path == google;
        let browser = if found.path.parent() == Some(google.as_path()) {
            names::chrome(&found.name)
        } else {
            names::browser(&found.name)
        };
        // In the owner's own folders a name with a dot belongs to Finder: `.localized`,
        // `.DS_Store`.
        if kind.of_owner() && found.name.starts_with('.') {
            return false;
        }
        match kind {
            Kind::Apps => !expanded && !browser,
            Kind::Browsers => matches!(place, Place::Itself(..)) || (!expanded && browser),
            Kind::Installers => names::installer(&found.name),
            Kind::Downloads => !names::installer(&found.name),
            Kind::Screenshots => {
                !found.folder && !found.link && names::screenshot(&found.path, &found.name)
            }
            Kind::Logs | Kind::Mail | Kind::Trash => true,
            Kind::Tools | Kind::Xcode | Kind::Docker => false,
        }
    }

    /// Why an object stays: it is a link, cannot be read, is more than a cache by name or by what
    /// lies inside, is in use, or is a mounted image.
    fn held(&self, kind: Kind, found: &Found) -> Option<String> {
        if found.link {
            return Some("Это ссылка. QtClean не убирает объекты через ссылки.".into());
        }
        if let Some(reason) = &found.unreadable {
            return Some(reason.clone());
        }
        if let (Kind::Apps, Some(Care::Held(reason))) = (kind, names::care(&found.name)) {
            return Some((*reason).into());
        }
        if let Some(reason) = places::guarded(kind, &found.path) {
            return Some(reason);
        }
        if let Some(busy) = match &self.activity {
            Ok(activity) => activity.busy(&found.path),
            Err(error) => Some(error.clone()),
        } {
            return Some(busy);
        }
        if kind != Kind::Installers {
            return None;
        }
        match self.mounted.get_or_init(names::mounted) {
            Ok(images) => super::identity(&found.path)
                .is_some_and(|id| images.contains(&id))
                .then(|| "Образ сейчас подключён. Извлеките его и повторите.".into()),
            Err(error) => Some(error.clone()),
        }
    }
}
