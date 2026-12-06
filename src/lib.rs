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
pub use projects::{owner, retire, scope, tails};
pub mod scan;
pub mod timeline;
// `src/` already holds as many modules as a reader takes in at once, so the vault's files sit
// beside the other per-project operations.
#[path = "projects/vault/mod.rs"]
pub mod vault;
mod worktrees;

pub fn apply_object(ticket: &model::Ticket) -> std::io::Result<()> {
    match ticket.object {
        model::Object::Worktree { .. } => worktrees::remove(ticket),
        _ => Err(std::io::Error::other(
            "Docker требует подтверждённую проверку объекта агентом для выбранного проекта.",
        )),
    }
}
