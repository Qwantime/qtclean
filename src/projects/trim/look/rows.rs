//! The rows of the board: what each one is, how it is decided, its id, and how rows are
//! weighed and ranked when a group or a folder shows only the largest of them.
use crate::{
    model::digest,
    owner::Decision,
    projects::{
        history::Way,
        sheet::{Kind, Place},
    },
    worktrees::Sorted,
};
use serde::Serialize;
use std::{cmp::Reverse, collections::HashMap, path::PathBuf};

/// A group shows at most this many rows, the largest. The rest is counted.
pub(super) const SHOWN: usize = 200;

/// The groups of the board, in the order it shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// What a build or an install brings back: findings of the groups build and packages.
    Rebuild,
    /// Linked checkouts of the project's repository.
    Worktrees,
    /// The Git store of a repository of its own: packed without losses, or cut down to the
    /// last snapshot.
    History,
    /// Session logs of agents outside the folder and their artefacts inside it.
    Agents,
    /// Data inside the folder that a rule calls protected.
    Backups,
    /// The rest inside the folder that Git does not track or that no rule recognized.
    Local,
    /// The project's Docker objects, shown for information.
    Docker,
    /// Leftovers outside the folder named after the project.
    Tails,
}
impl Section {
    pub(super) const ALL: [Self; 8] = [
        Self::Rebuild,
        Self::Worktrees,
        Self::History,
        Self::Agents,
        Self::Backups,
        Self::Local,
        Self::Docker,
        Self::Tails,
    ];
    /// The id of the group, as the survey names it.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Rebuild => "rebuild",
            Self::Worktrees => "worktrees",
            Self::History => "history",
            Self::Agents => "agents",
            Self::Backups => "backups",
            Self::Local => "local",
            Self::Docker => "docker",
            Self::Tails => "tails",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::projects::trim) enum State {
    /// May be cut as it stands.
    Free,
    /// May be cut only when the owner ticks this very row: the plan's confirmation lifts it.
    Locked,
    /// Cannot be cut now. The reason says why and what would lift it.
    Held,
}

impl State {
    /// The state as the survey and the brief name it.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Locked => "locked",
            Self::Held => "held",
        }
    }
}

/// How a row is decided, and how it goes.
pub(in crate::projects::trim) enum How {
    /// By the owner's checks, and to the Trash through them. `lock` is a lock of the trim's
    /// own on a row those checks let go, with its reason.
    Owner { lock: Option<String> },
    /// A linked checkout, by its state in Git.
    Checkout(Box<Sorted>),
    /// The Git store, by the `history` module. `lock` is the reason the owner's tick on this
    /// very row is needed; `way` is where a cut history would stay.
    Store {
        lock: Option<String>,
        way: Option<Way>,
    },
    /// The look decided it: it stays, for this reason.
    Held(String),
}

#[derive(Serialize)]
pub(in crate::projects::trim) struct Row {
    pub id: String,
    pub parent: Option<String>,
    pub title: String,
    pub kind: String,
    pub path: Option<PathBuf>,
    pub name: Option<String>,
    pub bytes: Option<u64>,
    pub changed_at: Option<u64>,
    pub state: State,
    pub reason: Option<String>,
    pub cautions: Vec<String>,
    pub restorable: bool,
    pub finding: Option<String>,
    #[serde(skip)]
    pub section: Section,
    /// What a step that cuts the row is called.
    #[serde(skip)]
    pub step: Kind,
    /// A build or an install brings it back, as long as Git does not track it.
    #[serde(skip)]
    pub rebuilt: bool,
    /// A leftover found only by a plain word, or a part of one.
    #[serde(skip)]
    pub plain: bool,
    /// The row's state on its own, before what lies below it is weighed.
    #[serde(skip)]
    pub own: State,
    #[serde(skip)]
    pub how: How,
    /// What the owner's checks said, before the row is decided.
    #[serde(skip)]
    pub decided: Option<Decision>,
    /// What a search inside the folder found, for a row whose folder is searched.
    #[serde(skip)]
    pub search: Option<Search>,
    /// The owner's token for the row as it stands, once it was decided.
    #[serde(skip)]
    pub token: Option<String>,
}
impl Row {
    /// A row not yet decided. Its id stays the same across scans: it is made of the group and
    /// of the path's own bytes, or of the name of what has no path. The rows of the Git store
    /// share its path, so their kind is part of it.
    pub(in crate::projects::trim) fn new(
        section: Section,
        title: String,
        kind: &str,
        place: Place,
        how: How,
    ) -> Self {
        let (path, name) = match place {
            Place::Path(path) => (Some(path), None),
            Place::Name(name) => (None, Some(name)),
        };
        let key = match (&path, &name) {
            (Some(path), _) => path.as_os_str().as_encoded_bytes(),
            (None, name) => name.as_deref().unwrap_or_default().as_bytes(),
        };
        let group = match section {
            Section::History => format!("{}\0{kind}", section.name()),
            _ => section.name().to_owned(),
        };
        let id = [b"trim-row-v1\0", group.as_bytes(), b"\0", key].concat();
        Self {
            id: digest(&id),
            parent: None,
            title,
            kind: kind.into(),
            path,
            name,
            bytes: None,
            changed_at: None,
            state: State::Held,
            reason: None,
            cautions: vec![],
            restorable: false,
            finding: None,
            step: match section {
                Section::Worktrees => Kind::Worktree,
                Section::History => Kind::History,
                Section::Docker => Kind::Docker,
                Section::Tails => Kind::Leftover,
                Section::Rebuild | Section::Agents | Section::Backups | Section::Local => {
                    Kind::Part
                }
            },
            section,
            rebuilt: false,
            plain: false,
            own: State::Held,
            how,
            decided: None,
            search: None,
            token: None,
        }
    }
}

/// What a search inside a folder found within its bounds.
#[derive(Clone, Default)]
pub(in crate::projects::trim) struct Search {
    pub settings: Vec<PathBuf>,
    /// Folders that hold a Git repository of their own, the folder itself included.
    pub repositories: Vec<PathBuf>,
    /// The walk did not reach everything: the budget ran out.
    pub cut_short: bool,
}
/// What a group or a folder holds beyond the rows it shows.
#[derive(Serialize)]
pub(in crate::projects::trim) struct More {
    pub count: usize,
    pub bytes: Option<u64>,
}
/// The sum of known sizes, or `None` when one is unknown.
fn total<'a>(sizes: impl IntoIterator<Item = &'a Option<u64>>) -> Option<u64> {
    sizes
        .into_iter()
        .try_fold(0u64, |sum, bytes| Some(sum.saturating_add((*bytes)?)))
}
/// Where the space lies, each byte once: every row's own size less what is known to lie in the
/// rows directly inside it, whatever their group. Of a row inside whose size is unknown, what
/// is known to lie inside that row is taken off instead, so that nothing counts twice. A row
/// of unknown size has no share of its own.
pub(in crate::projects::trim) fn shares(rows: &[Row]) -> Vec<Option<u64>> {
    let mut inside: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, row) in rows.iter().enumerate() {
        if let Some(parent) = row.parent.as_deref() {
            inside.entry(parent).or_default().push(at);
        }
    }
    /// What is known to lie inside the row at `at`.
    fn held(at: usize, rows: &[Row], inside: &HashMap<&str, Vec<usize>>, depth: usize) -> u64 {
        let Some(below) = inside.get(rows[at].id.as_str()).filter(|_| depth < 64) else {
            return 0;
        };
        let each = below.iter().map(|below| match rows[*below].bytes {
            Some(bytes) => bytes,
            None => held(*below, rows, inside, depth + 1),
        });
        each.fold(0u64, u64::saturating_add)
    }
    let shares = rows.iter().enumerate().map(|(at, row)| {
        let below = held(at, rows, &inside, 0);
        row.bytes.map(|bytes| bytes.saturating_sub(below))
    });
    shares.collect()
}
/// A group's size: its rows' shares added up, and whether a row of it has none, so that the
/// sum is only what is known. `None` when no row has a size.
pub(in crate::projects::trim) fn measured(
    shares: impl IntoIterator<Item = Option<u64>>,
) -> (Option<u64>, bool) {
    let (mut sum, mut known, mut unknown) = (0u64, false, false);
    for share in shares {
        match share {
            Some(bytes) => (sum, known) = (sum.saturating_add(bytes), true),
            None => unknown = true,
        }
    }
    ((known || !unknown).then_some(sum), unknown)
}
/// The rows to show, largest first, and what is left over.
pub(super) fn ranked(rows: &[Row], mut at: Vec<usize>) -> (Vec<usize>, Option<More>) {
    at.sort_by(|a, b| {
        let weight = |row: &Row| (Reverse(row.bytes.is_some()), Reverse(row.bytes));
        let (a, b) = (&rows[*a], &rows[*b]);
        weight(a)
            .cmp(&weight(b))
            .then_with(|| a.title.cmp(&b.title))
    });
    let rest = at.split_off(at.len().min(SHOWN));
    let more = (!rest.is_empty()).then(|| More {
        count: rest.len(),
        bytes: total(rest.iter().map(|at| &rows[*at].bytes)),
    });
    (at, more)
}
/// Takes the rows at `at` out of `rows`, in that order.
pub(super) fn take(rows: &mut [Option<Row>], at: &[usize]) -> Vec<Row> {
    at.iter().filter_map(|at| rows[*at].take()).collect()
}
