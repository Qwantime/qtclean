//! Removing a whole project with everything that belongs to it, on one confirmation.
//!
//! The plan lists every step in the order it will run. On the owner's confirmation the engine
//! first takes a snapshot of the project folder and of the project's Docker volumes into the
//! archive and proves that it can be given back. Only then does anything go: containers,
//! volumes, images, networks, linked Git checkouts, leftovers, session logs, and the folder
//! last. Unlike `retire`, unsaved Git work, Docker objects and protected data do not refuse
//! the removal: the snapshot keeps them and the plan shows them.
//!
//! What stands in for the project is the owner's choice (`Keep`), and without one it is the
//! snapshot. An export made before may stand in for it, if it still matches the project, its
//! volumes included, and its file is whole. With nothing saved, asked for by name, only moves
//! to the Trash happen and every Docker object of the project stays.

mod apply;
mod facts;
mod keep;
mod plan;
mod standin;
mod steps;
#[cfg(test)]
mod tests;
mod text;

pub use super::scope::Request;
pub use apply::Receipt;
pub use keep::Keep;
pub use plan::Plan;
use std::io::{self, Write};

/// What removing the project would do as things stand now, with `keep` standing in for it:
/// without a choice, the archive, blocked when the archive is not set up. Changes nothing.
pub fn plan(request: &Request, keep: Option<&Keep>) -> io::Result<Plan> {
    Plan::look(request, keep, None)
}

/// Looks again and carries out the plan this token was given for, with the same choice. An
/// error means that nothing was touched. After that the answer is a receipt of what was done,
/// also when a step failed and the rest was left as it was. Progress of the snapshot and one
/// line per step go to `progress`.
pub fn remove(
    request: &Request,
    keep: Option<&Keep>,
    token: &str,
    progress: &mut (dyn Write + Send),
) -> io::Result<Receipt> {
    let plan = plan(request, keep)?;
    plan.confirm(token)?;
    Ok(plan.carry_out(request, progress))
}
