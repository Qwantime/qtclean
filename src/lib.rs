pub mod agent;
mod catalog;
pub mod cleanup;
mod disk;
mod docker;
mod host;
pub mod model;
mod projects;
pub mod scan;
mod worktrees;

pub fn apply_object(ticket: &model::Ticket) -> std::io::Result<()> {
    match ticket.object {
        model::Object::Worktree { .. } => worktrees::remove(ticket),
        _ => docker::remove(ticket),
    }
}
