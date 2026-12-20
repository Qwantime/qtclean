//! The word of the owner's checks and of Git on each row, and of what lies below it: whether
//! the row may be cut as it stands, only on the owner's tick of that very row, or not now, and
//! why.
use super::{
    Look, local,
    rows::{How, Row, Section, State},
};
use crate::{host::each, owner::Decision, projects::sheet::Kind, worktrees::Standing};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

/// How many settings a reason names.
const NAMED: usize = 3;
const LARGE: &str = "Папка слишком велика, чтобы проверить её на настройки и ключи. Раскройте \
                     её и выберите части.";

impl Look<'_> {
    /// Decides the rows at `at` and every row below them as they stand now. Git is asked once
    /// per folder. Each row is decided on its own first, then by what lies below it.
    pub(in crate::projects::trim) fn judge(&mut self, at: &[usize]) {
        let all = self.below(at);
        let asked = all.iter().copied().filter(|at| {
            let row = &self.rows[*at];
            matches!(row.how, How::Owner { .. }) && row.decided.is_none() && row.path.is_some()
        });
        let asked: Vec<usize> = asked.collect();
        let paths = asked.iter().filter_map(|at| self.rows[*at].path.as_deref());
        let decisions = self.watch.judge(&paths.collect::<Vec<_>>(), false);
        for (at, decision) in asked.into_iter().zip(decisions) {
            self.rows[at].decided = Some(decision);
        }
        // The folders that are searched for settings, side by side.
        let wanted = all.iter().copied().filter_map(|at| {
            let row = &self.rows[at];
            let open = word(&row.how, row.decided.as_ref()).0 != State::Held;
            let wanted = row.search.is_none() && open && searched(row);
            wanted.then(|| Some((at, row.path.clone()?))).flatten()
        });
        let wanted: Vec<(usize, PathBuf)> = wanted.collect();
        let (budget, nested) = (self.budget, &self.nested);
        let found = each(&wanted, |(_, path)| local::search(path, budget, nested));
        for ((at, _), search) in wanted.into_iter().zip(found) {
            self.rows[at].search = Some(search);
        }
        for &at in &all {
            self.alone(at);
        }
        let beneath: Vec<_> = all.iter().map(|at| self.beneath(*at, &all)).collect();
        for (&at, word) in all.iter().zip(beneath) {
            if let Some((state, reason)) = word {
                (self.rows[at].state, self.rows[at].reason) = (state, Some(reason));
            }
        }
    }
    /// The owner's decisions on these rows with their lock lifted.
    pub(in crate::projects::trim) fn unlocked(&self, at: &[usize]) -> Vec<Decision> {
        let paths = at.iter().filter_map(|at| self.rows[*at].path.as_deref());
        self.watch.judge(&paths.collect::<Vec<_>>(), true)
    }

    /// The rows at `at` and every row below them, each once.
    fn below(&self, at: &[usize]) -> Vec<usize> {
        let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, row) in self.rows.iter().enumerate() {
            if let Some(parent) = &row.parent {
                children.entry(parent).or_default().push(index);
            }
        }
        let (mut all, mut open) = (BTreeSet::new(), at.to_vec());
        while let Some(next) = open.pop() {
            if all.insert(next) {
                let id = self.rows[next].id.as_str();
                open.extend(children.get(id).into_iter().flatten());
            }
        }
        all.into_iter().collect()
    }
    /// The row on its own: the owner's word or Git's, then what a search of its folder found.
    fn alone(&mut self, at: usize) {
        let budget = self.budget;
        let row = &mut self.rows[at];
        if let Some(decision) = &row.decided {
            row.cautions = decision.cautions.clone();
            row.token = decision.token.clone();
            row.restorable = row.rebuilt && decision.tracked == Some(false);
        }
        let (mut state, mut reason) = word(&row.how, row.decided.as_ref());
        if state != State::Held
            && searched(row)
            && let Some(path) = row.path.as_deref()
        {
            let search = row
                .search
                .get_or_insert_with(|| local::search(path, budget, &self.nested));
            let search = search.clone();
            let found: Vec<String> = search.settings.iter().map(|p| self.shown(p)).collect();
            if !found.is_empty() {
                let more = found.len().saturating_sub(NAMED);
                let mut named = found[..found.len().min(NAMED)].join(", ");
                if more > 0 {
                    named += &format!(" и ещё {more}");
                }
                state = State::Locked;
                reason = Some(format!(
                    "Внутри настройки или ключи вне Git: {named}. Они существуют только здесь."
                ));
                self.found.extend(found);
            } else if search.cut_short {
                (state, reason) = (State::Locked, Some(LARGE.into()));
            }
        }
        let row = &mut self.rows[at];
        (row.state, row.own, row.reason) = (state, state, reason);
    }
    /// What lies below a row that is not held on its own: a linked checkout or a row that is
    /// held hold it too, a row under a lock or a repository no row names lock it.
    fn beneath(&self, at: usize, all: &[usize]) -> Option<(State, String)> {
        let row = &self.rows[at];
        // The Git store holds no other row: its folder is Git's own.
        let own = row.state != State::Held && row.section != Section::History;
        let path = row.path.as_deref().filter(|_| own)?;
        let inside = |other: &Path| other != path && other.starts_with(path);
        let checkout = self.checkouts.iter().filter(|c| inside(c)).min();
        if let Some(checkout) = checkout {
            let checkout = self.shown(checkout);
            let reason =
                format!("Внутри рабочая копия Git {checkout}: уберите её отдельной строкой.");
            return Some((State::Held, reason));
        }
        let below = all.iter().map(|at| &self.rows[*at]);
        let below = below.filter(|r| r.path.as_deref().is_some_and(inside));
        let mut below: Vec<_> = below.collect();
        below.sort_by(|a, b| a.path.cmp(&b.path));
        let culprit = |state| below.iter().find(|r| r.state == state);
        if let Some(held) = culprit(State::Held) {
            let (place, why) = (self.shown(held.path.as_deref()?), held.reason.as_deref());
            let why = why.unwrap_or_default();
            return Some((
                State::Held,
                format!("Внутри {place}, который сейчас убрать нельзя: {why}"),
            ));
        }
        // What else lies below is named: as the reason of a row that is free on its own, after
        // the reason of one that is locked on its own. Unlocking it is a decision on that too.
        let named = |repo: &Path| {
            self.checkouts.iter().any(|c| c == repo)
                || self.rows.iter().any(|r| r.path.as_deref() == Some(repo))
        };
        let found = row.decided.iter().flat_map(|d| &d.repositories);
        let found = found.chain(row.search.iter().flat_map(|s| &s.repositories));
        let repository = found.filter(|repo| inside(repo) && !named(repo)).min();
        let below = match (culprit(State::Locked), repository) {
            (Some(locked), _) => {
                let place = self.shown(locked.path.as_deref()?);
                let why = locked.reason.as_deref().unwrap_or_default();
                format!("{place}, который под замком: {why}")
            }
            // A repository of its own: its local commits would go with the folder.
            (None, Some(repo)) => format!(
                "репозиторий Git {}: его локальные коммиты ушли бы в Корзину вместе с папкой.",
                self.shown(repo)
            ),
            (None, None) => return None,
        };
        let reason = match (row.state, row.reason.as_deref()) {
            (State::Locked, Some(own)) => format!("{own} Внутри ещё {below}"),
            _ => format!("Внутри {below}"),
        };
        Some((State::Locked, reason))
    }
}

/// Whether a row's folder is searched for settings and keys: a folder that neither a build nor
/// an install brings back. Packages ship example settings and test keys, so their folders are
/// not searched, and a session log is the agent's own.
fn searched(row: &Row) -> bool {
    matches!(row.how, How::Owner { .. })
        && matches!(
            row.section,
            Section::Local | Section::Backups | Section::Agents | Section::Tails
        )
        && !row.rebuilt
        && row.step != Kind::SessionLog
        && row
            .path
            .as_deref()
            .is_some_and(|path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()))
}

/// A row's own word: the owner's checks, Git's state of a checkout, or the look's.
fn word(how: &How, decided: Option<&Decision>) -> (State, Option<String>) {
    match how {
        How::Owner { lock } => {
            let Some(decision) = decided else {
                return (State::Held, Some("Движок не отпускает объект.".into()));
            };
            match (&decision.token, lock, decision.locked) {
                (Some(_), Some(lock), _) => (State::Locked, Some(lock.clone())),
                (Some(_), None, _) => (State::Free, None),
                (None, lock, true) => (
                    State::Locked,
                    lock.clone().or_else(|| decision.reason.clone()),
                ),
                (None, _, false) => (State::Held, decision.reason.clone()),
            }
        }
        How::Checkout(checkout) => {
            // Git's facts are a list. In one line each of them ends its own sentence.
            let closed = checkout.linked.facts.iter().map(|fact| {
                let open = !fact.ends_with(['.', '!', '?']);
                format!("{fact}{}", if open { "." } else { "" })
            });
            let facts = Some(closed.collect::<Vec<_>>().join(" "));
            match (
                &checkout.linked.ticket,
                checkout.standing,
                &checkout.discard,
            ) {
                (Some(_), _, _) => (State::Free, None),
                (None, Standing::Held, _) | (None, _, None) => (State::Held, facts),
                (None, _, Some(_)) => (State::Locked, facts),
            }
        }
        How::Store {
            lock: Some(lock), ..
        } => (State::Locked, Some(lock.clone())),
        How::Store { lock: None, .. } => (State::Free, None),
        How::Held(reason) => (State::Held, Some(reason.clone())),
    }
}
