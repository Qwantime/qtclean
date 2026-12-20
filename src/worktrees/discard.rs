//! Linked checkouts sorted by what keeps them, for an operation that may also send one with
//! unsaved work to the Trash: its folder goes there, Git forgets its record, its branch stays.
use super::{Checkout, Linked, STATUS, Standing, recorded, registered};
use crate::{
    disk,
    host::{Activity, each, git},
    model::{Ticket, digest},
};
use std::{
    io,
    path::{Path, PathBuf},
};

impl Checkout {
    /// The proof of the state in which a checkout that is not clean may go to the Trash: the
    /// commits and the listing of its files, ignored ones included. Beside it, whether that
    /// listing names any file, that is whether there is work that exists only in the folder.
    fn discard_ticket(&self, main: &Self) -> Option<(Ticket, bool)> {
        // The classification just read this listing, unless it stopped before it.
        let listing = match self.listing.get() {
            Some(listing) => listing.clone(),
            None => {
                let args = [&STATUS[..], &["--ignore-submodules=none"]].concat();
                let listing = git(&self.path, &args)
                    .and_then(|reply| reply.output())
                    .ok()?;
                let _ = self.listing.set(listing.clone());
                listing
            }
        };
        let facts = (
            "discard",
            &self.head,
            &self.branch,
            &main.head,
            digest(&listing),
        );
        Some((Ticket::new(self.object(main), facts), !listing.is_empty()))
    }
}

/// A linked checkout with how it may leave, for an operation that may also send one with
/// unsaved work to the Trash.
pub(crate) struct Sorted {
    pub linked: Linked,
    pub standing: Standing,
    pub branch: Option<String>,
    /// For a checkout without a removal ticket that nothing holds and that is not under a
    /// protected name: the proof of the state in which it may go to the Trash with its work.
    pub discard: Option<Ticket>,
    /// Files in the folder that no commit has.
    pub unsaved: bool,
    /// Git's listing of the files in the folder that it does not track, ignored ones
    /// included, as `git status --porcelain=v1 -z` gives it: what the classification read.
    pub listing: Option<Vec<u8>>,
}
/// Where the linked checkouts of `main` are, as Git lists them, without a look at them.
pub(crate) fn paths(main: &Path) -> io::Result<Vec<PathBuf>> {
    let records = registered(main)?;
    records[0].primary_of(main)?;
    Ok(records
        .into_iter()
        .skip(1)
        .map(|record| record.path)
        .collect())
}
/// `linked`, with every checkout sorted by what keeps it. Each checkout asks Git a few
/// questions of its own, so the checkouts are sorted side by side.
pub(crate) fn sorted(
    main: &Path,
    roots: &[PathBuf],
    activity: &Activity,
) -> io::Result<Vec<Sorted>> {
    let records = registered(main)?;
    let primary = &records[0];
    primary.primary_of(main)?;
    let sorted = each(&records[1..], |checkout| {
        let (linked, standing) = checkout.link(primary, roots, activity);
        let loose = linked.ticket.is_none()
            && standing != Standing::Held
            && !disk::preserved(&checkout.path);
        let discard = loose.then(|| checkout.discard_ticket(primary)).flatten();
        Sorted {
            listing: checkout.listing.get().cloned(),
            unsaved: discard.as_ref().is_some_and(|(_, unsaved)| *unsaved),
            discard: discard.map(|(ticket, _)| ticket),
            branch: checkout.branch.clone(),
            linked,
            standing,
        }
    });
    Ok(sorted)
}

/// Moves a checkout with unsaved work to the Trash through `trash`, then makes Git forget it
/// (`git worktree remove` of a folder that is gone touches only its record). The branch stays
/// in the repository. An error means nothing moved; after the move the answer is where the
/// folder went and whether Git forgot it.
pub(crate) fn discard<T>(
    ticket: &Ticket,
    trash: impl FnOnce(&Path) -> io::Result<T>,
) -> io::Result<(T, io::Result<()>)> {
    let (main, path, primary, checkout) = recorded(ticket)?;
    crate::docker::check_mounts(&[path])?;
    let usage = Activity::observe()?;
    let roots = [main.clone(), path.clone()];
    let (standing, _) = checkout.classify(&primary, &roots, Some(&usage));
    let current = checkout
        .discard_ticket(&primary)
        .map(|(current, _)| current);
    if standing == Standing::Held || disk::preserved(path) || current.as_ref() != Some(ticket) {
        return Err(io::Error::other(
            "состояние рабочей копии изменилось. Проверьте её ещё раз",
        ));
    }
    let text = path
        .to_str()
        .ok_or_else(|| io::Error::other("недопустимый путь"))?;
    let moved = trash(path)?;
    let forgotten = git(main, &["worktree", "remove", "--", text]).and_then(|r| r.output());
    Ok((moved, forgotten.map(drop)))
}
