//! The two ready choices of the board. Neither takes a locked row: only the owner's tick on
//! that very row lifts a lock. A row inside one already taken is not listed again.
use super::{
    Look, history,
    rows::{Row, Section, State},
};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

#[derive(Serialize)]
pub(super) struct Presets {
    /// What a build, an install or Git brings back, and packing the Git store.
    pub squeeze: Vec<String>,
    /// Everything but the code: `squeeze`, local data, backups and leftovers.
    pub code: Vec<String>,
}
impl Look<'_> {
    /// The ids of the rows a ready choice takes, without the rows inside one already taken.
    pub(super) fn presets(&self, shown: &[usize]) -> Presets {
        let rows = shown.iter().map(|at| &self.rows[*at]);
        // Packing the store loses nothing; cutting its history is never a ready choice.
        let squeeze = |row: &Row| {
            row.state == State::Free
                && match row.section {
                    Section::Rebuild | Section::Agents => row.restorable,
                    Section::Worktrees => true,
                    Section::History => row.kind == history::COMPACT,
                    _ => false,
                }
        };
        // No ready choice takes a locked row: only the owner's tick on that row lifts it.
        let code = |row: &Row| {
            squeeze(row)
                || row.state == State::Free
                    && matches!(
                        row.section,
                        Section::Local | Section::Backups | Section::Tails
                    )
        };
        Presets {
            squeeze: self.outermost(rows.clone().filter(|row| squeeze(row))),
            code: self.outermost(rows.filter(|row| code(row))),
        }
    }
    /// The ids of the rows that no other of them holds.
    fn outermost<'r>(&self, rows: impl Iterator<Item = &'r Row>) -> Vec<String> {
        let rows: Vec<&Row> = rows.collect();
        let ids: BTreeSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        let parents: HashMap<&str, Option<&str>> = self
            .rows
            .iter()
            .map(|row| (row.id.as_str(), row.parent.as_deref()))
            .collect();
        let inside = |row: &Row| {
            let mut above = row.parent.as_deref();
            while let Some(id) = above {
                if ids.contains(id) {
                    return true;
                }
                above = parents.get(id).copied().flatten();
            }
            false
        };
        let free = rows.into_iter().filter(|row| !inside(row));
        free.map(|row| row.id.clone()).collect()
    }
}
