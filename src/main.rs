use clap::{Args, Parser, Subcommand};
use qtclean::{cleanup::Plan, model::CleanupKind, scan};
use serde::Serialize;
use std::{io, path::PathBuf};
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    /// Inspect known development artifacts and print a JSON report.
    Scan {
        #[arg(long)]
        root: Vec<PathBuf>,
        #[arg(long)]
        rules: Option<PathBuf>,
        #[arg(long)]
        quick: bool,
        #[arg(long)]
        workspace_only: bool,
        #[arg(long)]
        no_docker: bool,
    },
    /// Preview an exact, recoverable cleanup batch.
    Plan(Selection),
    /// Rebuild a preview and recycle only when its digest still matches.
    Apply {
        #[command(flatten)]
        selection: Selection,
        #[arg(long)]
        confirm: String,
    },
}
#[derive(Args)]
struct Selection {
    #[arg(long, value_name = "cargo|npm")]
    kind: CleanupKind,
    #[arg(long)]
    path: PathBuf,
    #[arg(long, default_value_t = 7)]
    days: u16,
}
fn print<T: Serialize>(v: &T) -> io::Result<()> {
    serde_json::to_writer(io::stdout().lock(), v)?;
    println!();
    Ok(())
}
fn run() -> io::Result<()> {
    let cli = Cli::parse();
    let home = std::env::home_dir()
        .ok_or_else(|| io::Error::other("домашняя папка недоступна"))?
        .canonicalize()?;
    match cli.command {
        Commands::Scan {
            root,
            rules,
            quick,
            workspace_only,
            no_docker,
        } => print(&scan::run(
            &home,
            &root,
            rules.as_deref(),
            quick,
            workspace_only,
            !no_docker,
        )?),
        Commands::Plan(s) => print(&Plan::prepare(&home, s.kind, &s.path, s.days)?),
        Commands::Apply {
            selection: s,
            confirm,
        } => print(&Plan::apply(&home, s.kind, &s.path, s.days, &confirm)?),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
