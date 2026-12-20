//! The last decision about an object, taken right before it is touched. The object must still
//! be what the sweep's own code lists, and nothing may use it at that moment.
use super::{
    places::{self, Kind, Places},
    remove::same_volume,
};
use crate::{catalog::Catalog, disk, host::Activity, owner::Checks, scope::Snapshot};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Moment<'a, 'h> {
    home: &'a Path,
    places: &'a Places,
    snapshot: &'a Snapshot,
    catalog: &'a Catalog,
    /// Takes a look at open files.
    look: &'h mut dyn FnMut() -> Result<Activity, String>,
    /// How old the last look may be when the next object is decided.
    fresh: Duration,
    seen: Option<(Activity, Instant)>,
    /// Why a look at open files failed. Nothing more is taken in this run.
    failed: Option<String>,
    /// The owner's checks, made with the first look and kept for the run.
    checks: Option<Result<Checks<'a>, String>>,
}
impl<'a, 'h> Moment<'a, 'h> {
    pub(super) fn new(
        home: &'a Path,
        places: &'a Places,
        snapshot: &'a Snapshot,
        catalog: &'a Catalog,
        look: &'h mut dyn FnMut() -> Result<Activity, String>,
        fresh: Duration,
    ) -> Self {
        Self {
            home,
            places,
            snapshot,
            catalog,
            look,
            fresh,
            seen: None,
            failed: None,
            checks: None,
        }
    }

    /// Ok when the object may be touched now.
    pub(super) fn admit(&mut self, kind: Kind, path: &Path) -> Result<(), String> {
        // A look that failed is not asked again: it can take seconds every time.
        if let Some(reason) = &self.failed {
            return Err(reason.clone());
        }
        self.bounds(kind, path)?;
        // The first object of a run gets a look of its own; a later one gets one when the last
        // is too old.
        if self
            .seen
            .as_ref()
            .is_none_or(|(_, at)| at.elapsed() >= self.fresh)
        {
            match (self.look)() {
                Ok(activity) => self.seen = Some((activity, Instant::now())),
                Err(reason) => {
                    self.failed = Some(reason.clone());
                    return Err(reason);
                }
            }
        }
        let Some((activity, _)) = &self.seen else {
            return Err("Не удалось проверить, чем заняты файлы.".into());
        };
        if let Some(busy) = activity.busy(path) {
            return Err(busy);
        }
        if !kind.of_findings() {
            return Ok(());
        }
        if self.checks.is_none() {
            let seen = activity.clone();
            let checks = Checks::new(self.snapshot, self.home, seen);
            self.checks = Some(checks.map_err(|e| format!("Проверки владельца: {e}.")));
        }
        match &self.checks {
            Some(Ok(checks)) => checks.keeps(path).map_or(Ok(()), Err),
            Some(Err(error)) => Err(error.clone()),
            None => Err("Проверки владельца не выполнены.".into()),
        }
    }

    /// Limits that need no look at open files: the object is one the sweep's code lists, inside
    /// the home, reached without a link, on the home's volume and not the inventory's to keep.
    fn bounds(&self, kind: Kind, path: &Path) -> Result<(), String> {
        let refuse = |text: &str| Err(text.to_owned());
        if !Kind::offered().contains(&kind) {
            return refuse("Эта группа на этой системе не убирается.");
        }
        if !path
            .strip_prefix(self.home)
            .is_ok_and(|r| r.iter().next().is_some())
        {
            return refuse("Объект вне домашней папки.");
        }
        let known = if kind.of_findings() {
            let mut rows = self.snapshot.found_at(path);
            rows.any(|row| kind.finds(row, self.home, self.catalog))
        } else {
            self.places.of(kind).iter().any(|place| place.holds(path))
        };
        if !known {
            return refuse("Объект не лежит в месте, которое убирает QtClean.");
        }
        if places::left_to_inventory(self.snapshot, kind, path) {
            return refuse("Объект оставлен проверке: она его защищает или показывает отдельно.");
        }
        if !disk::physical(path) {
            return refuse("Путь изменился или проходит через ссылку.");
        }
        if !same_volume(self.home, path) {
            return refuse("Объект на другом томе.");
        }
        places::guarded(kind, path).map_or(Ok(()), Err)
    }
}
