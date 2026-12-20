//! Trimming a project: the owner goes through it by groups and decides in a few clicks what
//! stays. The survey shows the project as a handful of groups of rows, each row with whether it
//! may be cut and, when not, why. The plan for the rows the owner ticked has the shape of the
//! whole-project removal: steps in the order they run, what stays, what stands in the way, and
//! a token. One confirmation carries it out and gives a receipt.
//!
//! The trim has no safety rules of its own. A path is decided by the owner's checks (`owner`),
//! a linked checkout by its own state in Git (`worktrees`), a snapshot by the archive (`vault`).

mod apply;
mod look;
mod plan;
#[cfg(test)]
mod tests;

pub use super::scope::Request;
pub use apply::Receipt;
pub(crate) use look::reach::{matching, well_formed};
pub use look::{reach::Unfolded, rows::Section, survey::Survey};
pub use plan::Plan;

use super::{owner, scope::Snapshot};
use crate::model::now;
use look::{Look, Scope, local};
use serde::Deserialize;
use std::io::{self, Write};

/// What the owner ticked on the board.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The rows to cut, by id.
    pub cut: Vec<String>,
    /// The rows among them whose lock the owner lifts. A row that is locked when the plan is
    /// made goes only when it is named here.
    #[serde(default)]
    pub unlock: Vec<String>,
    /// Save the project folder into the archive and prove the snapshot before anything goes.
    #[serde(default)]
    pub snapshot: bool,
    /// The folder rows the owner unfolded, parents before children. Their children may be cut
    /// as rows of their own.
    #[serde(default)]
    pub inside: Vec<String>,
}

/// The project by groups as it stands now. `tails` also looks for leftovers outside the
/// project folder. Changes nothing.
pub fn survey(request: &Request, tails: bool) -> io::Result<Survey> {
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let sight = || owner::observe(&snapshot, request.home);
    let scope = Scope {
        tails,
        measure: true,
        budget: local::BUDGET,
    };
    Look::observe(request, &snapshot, sight, scope)?.survey()
}

/// The survey as the text a model reads. Beside the survey it measures what the largest
/// folders of `local` and `backups` hold, for two seconds at most. Changes nothing.
pub fn brief(request: &Request, tails: bool) -> io::Result<String> {
    Ok(survey(request, tails)?.text())
}

/// The children of the last of the folder rows in `path`, as the brief lists rows. Changes
/// nothing.
pub fn brief_inside(request: &Request, path: &[String]) -> io::Result<String> {
    Ok(unfold(request, path)?.brief(now()))
}

/// The rows these ids name, by whole id and with their state (`free`, `locked`, `held`),
/// once the rows in `inside` were unfolded in turn: also children and rows the board does not
/// list. A short id names one row or is refused. Changes nothing.
pub fn named(
    request: &Request,
    inside: &[String],
    ids: &[String],
) -> io::Result<Vec<(String, &'static str)>> {
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let sight = || owner::observe(&snapshot, request.home);
    let scope = Scope {
        tails: false,
        measure: false,
        budget: local::BUDGET,
    };
    Look::observe(request, &snapshot, sight, scope)?.named(inside, ids)
}

/// The ids of every row the board has for the project now, sizes aside. Changes nothing.
pub fn ids(request: &Request) -> io::Result<Vec<String>> {
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let sight = || owner::observe(&snapshot, request.home);
    let scope = Scope {
        tails: false,
        measure: false,
        budget: local::BUDGET,
    };
    Ok(Look::observe(request, &snapshot, sight, scope)?.ids())
}

/// The children of a folder row: the rows in `path` are unfolded in turn, parents before
/// children, and the answer lists what the last one holds. Changes nothing.
pub fn unfold(request: &Request, path: &[String]) -> io::Result<Unfolded> {
    let snapshot = Snapshot::load(request.report, request.scan)?;
    let sight = || owner::observe(&snapshot, request.home);
    let scope = Scope {
        tails: false,
        measure: false,
        budget: local::BUDGET,
    };
    let mut look = Look::observe(request, &snapshot, sight, scope)?;
    let mut last = (vec![], false);
    for id in path {
        last = look.unfold(id)?;
    }
    let (children, limited) = last;
    Ok(look.unfolded(children, limited))
}

/// What cutting the chosen rows would do as things stand now. Changes nothing.
pub fn plan(request: &Request, choice: &Choice) -> io::Result<Plan> {
    Plan::of(request, choice)
}

/// Looks again and carries out the plan this token was given for. An error means that nothing
/// was touched. After that the answer is a receipt of what was done, also when a step failed
/// and the rest was left as it was. Progress of a snapshot goes to `progress`.
pub fn apply(
    request: &Request,
    choice: &Choice,
    token: &str,
    progress: &mut (dyn Write + Send),
) -> io::Result<Receipt> {
    let plan = plan(request, choice)?;
    plan.confirm(token)?;
    Ok(plan.carry_out(request, choice, progress))
}
