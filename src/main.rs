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
    /// Inspect backup file metadata and prove identical sibling archives locally.
    InspectBackups {
        #[arg(long)]
        path: PathBuf,
    },
    /// Recheck an individual duplicate, then move it to the native Trash.
    RecycleCopy {
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        item: PathBuf,
        #[arg(long)]
        confirm: String,
    },
    /// Serve the saved project inventory and review proposals to an owner's agent over stdio.
    Mcp {
        #[arg(long)]
        local_paths: bool,
        #[arg(long)]
        report_dir: Option<PathBuf>,
    },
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
    /// List individually selectable cache objects.
    Choices {
        #[command(flatten)]
        selection: Selection,
        /// For inline selection avoid sizing packages that have no reference archive.
        #[arg(long)]
        eligible_only: bool,
    },
    /// Revalidate and recycle one cache object from a preview.
    Recycle {
        #[command(flatten)]
        selection: Selection,
        #[arg(long)]
        item: PathBuf,
        #[arg(long)]
        confirm: String,
    },
    /// Revalidate a selected Git or Docker object, then remove that exact object.
    RemoveObject {
        #[arg(long)]
        ticket: String,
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
    #[arg(long, value_name = "cargo|npm|webpack")]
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
        Commands::InspectBackups { path } => {
            print(&qtclean::cleanup::backup::BackupInventory::inspect(&path)?)
        }
        Commands::RecycleCopy {
            path,
            item,
            confirm,
        } => print(&qtclean::cleanup::backup::BackupInventory::recycle(
            &path, &item, &confirm,
        )?),
        Commands::Mcp {
            local_paths,
            report_dir,
        } => qtclean::agent::serve(
            report_dir.unwrap_or_else(|| {
                home.join(if cfg!(target_os = "macos") {
                    "Library/Application Support/QtClean"
                } else {
                    ".local/share/qtclean"
                })
            }),
            local_paths,
        ),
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
        Commands::Choices {
            selection: s,
            eligible_only,
        } => print(&Plan::choices(
            &home,
            s.kind,
            &s.path,
            s.days,
            eligible_only,
        )?),
        Commands::Recycle {
            selection: s,
            item,
            confirm,
        } => print(&Plan::one(&home, s.kind, &s.path, s.days, &item, &confirm)?),
        Commands::RemoveObject { ticket } => {
            qtclean::apply_object(&serde_json::from_str(&ticket)?)?;
            print(&serde_json::json!({"removed":true}))
        }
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
