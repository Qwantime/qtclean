pub mod agent;
mod catalog;
pub mod cleanup;
mod discovery;
mod disk;
mod docker;
mod host;
pub mod model;
mod projects;
#[cfg(unix)]
pub use projects::files;
pub use projects::{owner, retire, scope, tails, vault, whole};
pub mod scan;
pub mod timeline;
mod worktrees;

pub fn apply_object(ticket: &model::Ticket) -> std::io::Result<()> {
    match ticket.object {
        model::Object::Worktree { .. } => worktrees::remove(ticket),
        _ => Err(std::io::Error::other(
            "Docker требует подтверждённую проверку объекта агентом для выбранного проекта.",
        )),
    }
}
