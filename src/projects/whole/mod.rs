//! Removing a whole project with everything that belongs to it, on one confirmation.
//!
//! The plan lists every step in the order it will run. On the owner's confirmation the engine
//! first takes a snapshot of the project folder and of the project's Docker volumes into the
//! archive and proves that it can be given back. Only then does anything go: containers,
//! volumes, images, networks, linked Git checkouts, leftovers, session logs, and the folder
//! last. Unlike `retire`, unsaved Git work, Docker objects and protected data do not refuse
//! the removal: the snapshot keeps them and the plan shows them.

mod apply;
mod facts;
mod git;
mod plan;
#[cfg(test)]
mod tests;
mod text;

pub use apply::Receipt;
pub use plan::Plan;
use std::{
    io::{self, Write},
    path::Path,
};

/// Which project of which inventory, and where the archive is set up.
pub struct Request<'a> {
    pub report: &'a Path,
    pub scan: &'a str,
    pub project: &'a str,
    /// The app's folder: the archive keeps its settings there in `vault.json`.
    pub config: &'a Path,
    pub home: &'a Path,
}

/// What removing the project would do as things stand now. Changes nothing.
pub fn plan(request: &Request) -> io::Result<Plan> {
    facts::observe(request).map(Plan::compose)
}

/// Looks again and carries out the plan this token was given for. An error means that
/// nothing was touched. After that the answer is a receipt of what was done, also when a step
/// failed and the rest was left as it was. Progress of the snapshot goes to `progress`.
pub fn remove(
    request: &Request,
    token: &str,
    progress: &mut (dyn Write + Send),
) -> io::Result<Receipt> {
    let plan = plan(request)?;
    plan.confirm(token)?;
    Ok(plan.carry_out(request, progress))
}
