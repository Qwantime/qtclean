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
    /// Find Docker tickets with fresh, exclusive project ownership for the agent's review.
    ProjectDocker(ProjectScope),
    /// Check whether the complete primary checkout can move to Finder Trash.
    ProjectRoot(ProjectScope),
    RecycleProject {
        #[command(flatten)]
        scope: ProjectScope,
        #[arg(long)]
        confirm: String,
    },
    /// Plan the removal of a whole project with its Docker objects, linked checkouts,
    /// leftovers and session logs, after a snapshot into the archive.
    WholePlan(Whole),
    /// Take the snapshot, prove it and carry out the confirmed plan. Progress goes to stderr.
    WholeRemove {
        #[command(flatten)]
        whole: Whole,
        #[arg(long)]
        confirm: String,
    },
    RemoveProjectDocker {
        #[command(flatten)]
        scope: ProjectScope,
        #[arg(long)]
        ticket: String,
        #[arg(long)]
        permit: String,
    },
    /// Read local date evidence for an existing inventory, including older saved reports.
    Dates {
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        scan: String,
    },
    /// List a folder from the inventory with sizes and the owner's option for each child.
    Contents {
        #[command(flatten)]
        saved: Saved,
        #[arg(long)]
        path: PathBuf,
    },
    /// Check whether objects can move to the Trash on the owner's decision.
    OwnerPreview {
        #[command(flatten)]
        saved: Saved,
        #[arg(long, required = true)]
        path: Vec<PathBuf>,
        /// Lift the protection of these objects for this request.
        #[arg(long)]
        unlock: bool,
    },
    /// Recheck one object and move it to the native Trash.
    RecyclePath {
        #[command(flatten)]
        saved: Saved,
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        unlock: bool,
        #[arg(long)]
        confirm: String,
    },
    /// Find leftovers named after a project in standard per-user locations.
    Tails(ProjectScope),
    /// The largest files under the given folders. Application data, bundles and Git
    /// internals are not searched.
    Large {
        #[arg(long, required = true)]
        root: Vec<PathBuf>,
        #[arg(long, default_value_t = 50)]
        min_mb: u64,
        #[arg(long, default_value_t = 500)]
        limit: usize,
    },
    /// Files with identical content under the given folders, proven by SHA-256.
    Duplicates {
        #[arg(long, required = true)]
        root: Vec<PathBuf>,
        #[arg(long, default_value_t = 1)]
        min_mb: u64,
        #[arg(long, default_value_t = 300)]
        limit: usize,
    },
    /// Check whether the owner's own files can move to the Trash.
    FilePreview {
        #[arg(long, required = true)]
        path: Vec<PathBuf>,
    },
    /// Recheck one of the owner's own files and move it to the native Trash.
    RecycleFile {
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        confirm: String,
        /// The copy that stays when the file goes as a duplicate. It is compared again.
        #[arg(long)]
        copy_of: Option<PathBuf>,
    },
    /// Inspect backup file metadata and prove identical sibling archives locally.
    InspectBackups {
        #[arg(long)]
        path: PathBuf,
    },
    /// Recheck an individual duplicate, then move it to the native Trash.
    RecycleCopy {
        #[arg(long)]
        scope: Option<String>,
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
        #[arg(long, requires = "project")]
        desk: Option<PathBuf>,
        #[arg(long, requires = "desk")]
        project: Option<String>,
    },
    /// Interactive project workspace in the embedded Qtbar PTY.
    ProjectConsole {
        #[arg(long)]
        desk: PathBuf,
        #[arg(long)]
        guide: PathBuf,
        #[arg(long)]
        report_dir: PathBuf,
        #[arg(long)]
        parent: i32,
        #[arg(long, value_name = "claude|codex", default_value = "claude")]
        agent: qtclean::agent::console::Agent,
        /// Model id or alias. Each provider has its own default.
        #[arg(long)]
        model: Option<String>,
        /// Reasoning effort. Each provider has its own default.
        #[arg(long)]
        effort: Option<String>,
    },
    /// Ask the project agent one question without a terminal. The answer is printed as it
    /// arrives; the exit code tells whether the agent finished it.
    ProjectAsk {
        #[arg(long)]
        desk: PathBuf,
        #[arg(long)]
        guide: PathBuf,
        #[arg(long)]
        report_dir: PathBuf,
        #[arg(long, value_name = "claude|codex", default_value = "claude")]
        agent: qtclean::agent::console::Agent,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        question: String,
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
        /// A folder that keeps sizes between scans. With it a scan measures again only what
        /// the volume's change journal names since the last one.
        #[arg(long)]
        memory: Option<PathBuf>,
        /// Measure everything, and still leave a memory for the next scan.
        #[arg(long, requires = "memory")]
        fresh: bool,
    },
    /// List individually selectable cache objects.
    Choices {
        #[command(flatten)]
        selection: Selection,
        /// For inline selection avoid sizing packages that have no reference archive.
        #[arg(long)]
        eligible_only: bool,
        /// Include current and retained build generations with the reason for their status.
        #[arg(long)]
        build_status: bool,
    },
    /// Revalidate and recycle one cache object from a preview.
    Recycle {
        #[arg(long)]
        scope: Option<String>,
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
        scope: Option<String>,
        #[arg(long)]
        ticket: String,
    },
    /// Archive projects and Docker volumes in a restic repository and unfold them back.
    #[command(subcommand)]
    Vault(Vault),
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
struct Saved {
    #[arg(long)]
    report: PathBuf,
    #[arg(long)]
    scan: String,
}
#[derive(Args)]
struct ProjectScope {
    #[arg(long)]
    report: PathBuf,
    #[arg(long)]
    scan: String,
    #[arg(long)]
    project: String,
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
#[derive(Args)]
struct Config {
    /// The app's folder. The vault keeps its settings there in `vault.json`.
    #[arg(long)]
    config: PathBuf,
}
#[derive(Args)]
struct Whole {
    #[command(flatten)]
    scope: ProjectScope,
    #[command(flatten)]
    dir: Config,
}
impl Whole {
    fn request<'a>(&'a self, home: &'a std::path::Path) -> qtclean::whole::Request<'a> {
        qtclean::whole::Request {
            report: &self.scope.report,
            scan: &self.scope.scan,
            project: &self.scope.project,
            config: &self.dir.config,
            home,
        }
    }
}
#[derive(Args)]
#[group(required = true, multiple = false)]
struct Place {
    /// A new or empty folder.
    #[arg(long)]
    target: Option<PathBuf>,
    /// The folder the snapshot was taken of, if it is gone or empty.
    #[arg(long)]
    original: bool,
    /// A Docker volume, for a volume snapshot.
    #[arg(long)]
    volume: Option<String>,
}
#[derive(Subcommand)]
enum Vault {
    /// Show whether restic and the repository are ready and what the repository holds.
    Status(Config),
    /// Remember the repository and create it if needed. A keychain password is one line of stdin.
    Setup {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        repo: String,
        #[arg(long, value_name = "keychain|none")]
        password: qtclean::vault::Password,
        #[arg(long, value_name = "auto|max|off", default_value = "auto")]
        compression: qtclean::vault::Compression,
    },
    /// Snapshot a project folder and the named Docker volumes. Progress goes to stderr.
    Backup {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        project: PathBuf,
        /// A path inside the project to leave out.
        #[arg(long)]
        exclude: Vec<PathBuf>,
        #[arg(long)]
        volume: Vec<String>,
        #[arg(long)]
        label: Option<String>,
    },
    /// List snapshots, all or those of one project folder name.
    Snapshots {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        project: Option<String>,
    },
    /// Unfold a snapshot and verify what was written.
    Restore {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        snapshot: String,
        #[command(flatten)]
        place: Place,
        /// Empty a volume that holds data before unfolding into it.
        #[arg(long, conflicts_with_all = ["target", "original"])]
        replace: bool,
    },
    /// Remove one snapshot and the data only it needed.
    Forget {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        snapshot: String,
    },
    /// Check the repository, and with `--full` read all its data.
    Verify {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        snapshot: Option<String>,
        #[arg(long)]
        full: bool,
    },
}
fn vault(command: Vault) -> io::Result<()> {
    use qtclean::vault;
    match command {
        Vault::Status(dir) => print(&vault::status(&dir.config)?),
        Vault::Setup {
            dir,
            repo,
            password,
            compression,
        } => print(&vault::setup(
            &dir.config,
            &repo,
            password,
            compression,
            &mut io::stdin().lock(),
        )?),
        Vault::Backup {
            dir,
            project,
            exclude,
            volume,
            label,
        } => {
            let request = vault::Backup {
                project: &project,
                excludes: &exclude,
                volumes: &volume,
                label: label.as_deref(),
            };
            print(&vault::backup(&dir.config, &request, &mut io::stderr())?)
        }
        Vault::Snapshots { dir, project } => {
            print(&vault::snapshots(&dir.config, project.as_deref())?)
        }
        Vault::Restore {
            dir,
            snapshot,
            place,
            replace,
        } => {
            let destination = match (&place.target, &place.volume) {
                (Some(folder), _) => vault::Destination::Folder(folder),
                (_, Some(name)) => vault::Destination::Volume { name, replace },
                _ => vault::Destination::Original,
            };
            let done = vault::restore(&dir.config, &snapshot, destination, &mut io::stderr())?;
            print(&done)
        }
        Vault::Forget { dir, snapshot } => print(&vault::forget(&dir.config, &snapshot)?),
        Vault::Verify {
            dir,
            snapshot,
            full,
        } => print(&vault::verify(&dir.config, snapshot.as_deref(), full)?),
    }
}
fn print<T: Serialize>(v: &T) -> io::Result<()> {
    serde_json::to_writer(io::stdout().lock(), v)?;
    println!();
    Ok(())
}
fn validate(
    scope: Option<String>,
    root: &std::path::Path,
    target: &std::path::Path,
) -> io::Result<()> {
    if let Some(auth) = scope {
        serde_json::from_str::<qtclean::scope::LocalAuthorization>(&auth)?
            .validate(root, target)?;
    }
    Ok(())
}
fn run() -> io::Result<()> {
    let cli = Cli::parse();
    let home = std::env::home_dir()
        .ok_or_else(|| io::Error::other("домашняя папка недоступна"))?
        .canonicalize()?;
    match cli.command {
        Commands::ProjectDocker(s) => print(&qtclean::scope::docker_candidates(
            &s.report, &s.scan, &s.project,
        )?),
        Commands::ProjectRoot(s) => print(&qtclean::retire::preview(
            &s.report, &s.scan, &s.project, &home,
        )?),
        Commands::RecycleProject { scope: s, confirm } => print(&qtclean::retire::apply(
            &s.report, &s.scan, &s.project, &home, &confirm,
        )?),
        Commands::WholePlan(whole) => print(&qtclean::whole::plan(&whole.request(&home))?),
        Commands::WholeRemove { whole, confirm } => print(&qtclean::whole::remove(
            &whole.request(&home),
            &confirm,
            &mut io::stderr(),
        )?),
        Commands::RemoveProjectDocker {
            scope: s,
            ticket,
            permit,
        } => {
            qtclean::scope::remove_docker(
                &s.report,
                &s.scan,
                &s.project,
                &serde_json::from_str(&ticket)?,
                &serde_json::from_str(&permit)?,
            )?;
            print(&serde_json::json!({"removed":true}))
        }
        Commands::Contents { saved, path } => print(&qtclean::owner::contents(
            &saved.report,
            &saved.scan,
            &path,
            &home,
        )?),
        Commands::OwnerPreview {
            saved,
            path,
            unlock,
        } => print(&qtclean::owner::preview(
            &saved.report,
            &saved.scan,
            &path,
            &home,
            unlock,
        )?),
        Commands::RecyclePath {
            saved,
            path,
            unlock,
            confirm,
        } => print(&qtclean::owner::recycle(
            &saved.report,
            &saved.scan,
            &path,
            &home,
            unlock,
            &confirm,
        )?),
        Commands::Large {
            root,
            min_mb,
            limit,
        } => print(&qtclean::files::large(
            &home,
            &root,
            min_mb * 1_000_000,
            limit,
        )),
        Commands::Duplicates {
            root,
            min_mb,
            limit,
        } => print(&qtclean::files::duplicates(
            &home,
            &root,
            min_mb * 1_000_000,
            limit,
        )),
        Commands::FilePreview { path } => print(&qtclean::files::preview(&home, &path)?),
        Commands::RecycleFile {
            path,
            confirm,
            copy_of,
        } => print(&qtclean::files::recycle(
            &home,
            &path,
            &confirm,
            copy_of.as_deref(),
        )?),
        Commands::Tails(s) => print(&qtclean::owner::tails(
            &s.report, &s.scan, &s.project, &home,
        )?),
        Commands::Dates { report, scan } => print(&qtclean::timeline::saved(&report, &scan)?),
        Commands::InspectBackups { path } => {
            print(&qtclean::cleanup::backup::BackupInventory::inspect(&path)?)
        }
        Commands::RecycleCopy {
            path,
            item,
            confirm,
            scope,
        } => {
            validate(scope, &path, &path.join(&item))?;
            print(&qtclean::cleanup::backup::BackupInventory::recycle(
                &path, &item, &confirm,
            )?)
        }
        Commands::Mcp {
            local_paths,
            report_dir,
            project,
            desk,
        } => qtclean::agent::serve(
            report_dir.unwrap_or_else(|| {
                home.join(if cfg!(target_os = "macos") {
                    "Library/Application Support/QtClean"
                } else {
                    ".local/share/qtclean"
                })
            }),
            local_paths,
            project
                .zip(desk)
                .map(|(p, d)| qtclean::agent::Desk::new(p, d)),
        ),
        Commands::ProjectConsole {
            desk,
            guide,
            report_dir,
            parent,
            agent,
            model,
            effort,
        } => qtclean::agent::console::run(&desk, &guide, &report_dir, parent, agent, model, effort),
        Commands::ProjectAsk {
            desk,
            guide,
            report_dir,
            agent,
            model,
            effort,
            question,
        } => {
            let done = qtclean::agent::console::ask(
                &desk,
                &guide,
                &report_dir,
                agent,
                (model, effort),
                &question,
            )?;
            if !done {
                std::process::exit(1);
            }
            Ok(())
        }
        Commands::Scan {
            root,
            rules,
            quick,
            workspace_only,
            no_docker,
            memory,
            fresh,
        } => print(&scan::run(
            &home,
            &root,
            rules.as_deref(),
            quick,
            workspace_only,
            !no_docker,
            memory.as_deref().map(|folder| (folder, fresh)),
        )?),
        Commands::Choices {
            selection: s,
            build_status: true,
            ..
        } => print(&Plan::generations(s.kind, &s.path, s.days)?),
        Commands::Choices {
            selection: s,
            eligible_only,
            ..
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
            scope,
        } => {
            validate(scope, &s.path, &item)?;
            print(&Plan::one(&home, s.kind, &s.path, s.days, &item, &confirm)?)
        }
        Commands::RemoveObject { ticket, scope } => {
            let t: qtclean::model::Ticket = serde_json::from_str(&ticket)?;
            if let qtclean::model::Object::Worktree { path, .. } = &t.object {
                validate(scope, path, path)?;
            }
            qtclean::apply_object(&t)?;
            print(&serde_json::json!({"removed":true}))
        }
        Commands::Vault(command) => vault(command),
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
