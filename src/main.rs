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
    WholePlan {
        #[command(flatten)]
        whole: Whole,
        #[command(flatten)]
        keep: Keeping,
    },
    /// Take the snapshot, prove it and carry out the confirmed plan. Progress goes to stderr.
    WholeRemove {
        #[command(flatten)]
        whole: Whole,
        #[command(flatten)]
        keep: Keeping,
        #[arg(long)]
        confirm: String,
    },
    /// Show a project by groups: what may be cut as it stands, what only when the owner ticks
    /// it, and what not now, with the reason. Changes nothing.
    Survey {
        #[command(flatten)]
        whole: Whole,
        /// Also look for leftovers outside the project folder.
        #[arg(long)]
        tails: bool,
        /// List the children of this folder row instead. Given several times, the rows are
        /// unfolded in turn, parents before children, and the last one is listed.
        #[arg(long)]
        inside: Vec<String>,
        /// Print the text a model reads instead of JSON: one row per line, short ids, and what
        /// the largest folders of `local` and `backups` hold.
        #[arg(long)]
        brief: bool,
        /// Print both from one look: the survey's JSON on one line, as without this option, and
        /// as soon as it is ready; then `{"brief": "<the text a model reads>"}` on a second line.
        #[arg(long, conflicts_with_all = ["brief", "inside"])]
        both: bool,
    },
    /// Plan the cut of the rows chosen on stdin: `{"cut": [ids], "snapshot": false}`.
    TrimPlan(Whole),
    /// Carry out the confirmed plan of the rows chosen on stdin. Progress of a snapshot goes
    /// to stderr.
    TrimApply {
        #[command(flatten)]
        whole: Whole,
        #[arg(long)]
        confirm: String,
    },
    /// Bring back the Git history that QtClean cut, from the server or the archive. Progress
    /// goes to stderr.
    HistoryRestore(Whole),
    /// Have QtArchitect write the record of a project into QtClean's records folder, or with
    /// `--probe` only say whether it is found. Progress lines go to stderr as they come.
    Record(Recording),
    /// The records QtClean noted whose files still exist, newest first.
    Records {
        #[command(flatten)]
        dir: Config,
        /// With the inventory each record says whether its project is still in it.
        #[arg(long, requires = "scan")]
        report: Option<PathBuf>,
        #[arg(long, requires = "report")]
        scan: Option<String>,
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
    /// The ordinary junk of the home folder by group: caches, logs, installers, downloads,
    /// screenshots, the Trash. Changes nothing. One progress line per group goes to stderr.
    Sweep(Sweeping),
    /// Sweep again and take the rows named on stdin as {"take": [ids]}: caches and logs are
    /// deleted, the owner's files go to the Trash, the Trash row empties it.
    SweepApply(Sweeping),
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
        /// The guide the agent was started with: the ready-made commands lie beside it.
        #[arg(long, requires = "desk")]
        guide: Option<PathBuf>,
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
struct Sweeping {
    #[command(flatten)]
    saved: Saved,
    /// Read no place macOS would ask the owner about, unless the engine has Full Disk Access.
    #[arg(long)]
    quiet: bool,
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
struct Keeping {
    /// What stands in for the project once it is gone: a snapshot into the archive, nothing
    /// (only moves to the Trash, Docker objects stay), or an export made before. Without it,
    /// the archive.
    #[arg(long, value_name = "archive|none|export:<file>")]
    keep: Option<qtclean::whole::Keep>,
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
        /// Also a snapshot of a cut Git history, which cannot come back without it.
        #[arg(long)]
        history: bool,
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
    /// Pack a project and the named Docker volumes into one file under a password, the first
    /// line of stdin, with a note beside it. Progress goes to stderr.
    Export {
        #[command(flatten)]
        dir: Config,
        #[arg(long)]
        project: PathBuf,
        /// The folder outside the project that gets the file and its note.
        #[arg(long)]
        to: PathBuf,
        /// A path inside the project to leave out.
        #[arg(long)]
        exclude: Vec<PathBuf>,
        #[arg(long)]
        volume: Vec<String>,
        #[arg(long)]
        label: Option<String>,
    },
    /// Unfold an exported file into a new or empty folder and the named Docker volumes, with
    /// the password as the first line of stdin. With `--list`, print what the file holds.
    Import {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, required_unless_present = "list")]
        to: Option<PathBuf>,
        /// A volume of the export and the Docker volume it goes to.
        #[arg(long, value_name = "name=target", conflicts_with = "list")]
        volume: Vec<qtclean::vault::VolumeTarget>,
        #[arg(long, conflicts_with = "to")]
        list: bool,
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
        Vault::Forget {
            dir,
            snapshot,
            history,
        } => print(&vault::forget(&dir.config, &snapshot, history)?),
        Vault::Verify {
            dir,
            snapshot,
            full,
        } => print(&vault::verify(&dir.config, snapshot.as_deref(), full)?),
        Vault::Export {
            dir,
            project,
            to,
            exclude,
            volume,
            label,
        } => {
            let request = vault::Export {
                project: &project,
                to: &to,
                excludes: &exclude,
                volumes: &volume,
                label: label.as_deref(),
            };
            let typed = vault::typed()?;
            let typed = &mut typed.as_bytes();
            print(&vault::export(
                &dir.config,
                &request,
                typed,
                &mut io::stderr(),
            )?)
        }
        Vault::Import { file, to: None, .. } => print(&vault::manifest(&file)?),
        Vault::Import {
            file,
            to: Some(to),
            volume,
            ..
        } => {
            let request = vault::Import {
                file: &file,
                to: &to,
                volumes: &volume,
            };
            let typed = vault::typed()?;
            print(&vault::import(
                &request,
                &mut typed.as_bytes(),
                &mut io::stderr(),
            )?)
        }
    }
}
/// A record of a project, or `--probe`.
#[derive(Args)]
struct Recording {
    #[command(flatten)]
    dir: Config,
    /// Only say whether QtArchitect is found, where and which version.
    #[arg(long, conflicts_with_all = ["report", "scan", "project", "sessions", "provider",
        "model", "effort", "fresh"])]
    probe: bool,
    /// QtClean's folder for records and exports, into the settings; empty for the default.
    #[arg(long, requires = "probe")]
    folder: Option<std::ffi::OsString>,
    /// The path of qt-architect, into the settings; empty for none.
    #[arg(long, requires = "probe")]
    program: Option<std::ffi::OsString>,
    #[arg(long, required_unless_present = "probe")]
    report: Option<PathBuf>,
    #[arg(long, required_unless_present = "probe")]
    scan: Option<String>,
    #[arg(long, required_unless_present = "probe")]
    project: Option<String>,
    /// Give QtArchitect the agent session logs the inventory links to the project.
    #[arg(long)]
    sessions: bool,
    #[arg(long, value_name = "claude|codex")]
    provider: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    /// QtArchitect does not take a ready answer from its cache.
    #[arg(long)]
    fresh: bool,
}
/// Prints the record's answer and ends with its exit code.
fn record(r: Recording, home: &std::path::Path) -> io::Result<()> {
    use qtclean::records;
    let config = &r.dir.config;
    let (Some(report), Some(scan), Some(project)) = (&r.report, &r.scan, &r.project) else {
        let folder = r.folder.as_deref().map(std::path::Path::new);
        let program = r.program.as_deref().map(std::path::Path::new);
        return print(&records::probe(config, home, folder, program)?);
    };
    let request = qtclean::whole::Request {
        report,
        scan,
        project,
        config,
        home,
    };
    let options = records::Options {
        sessions: r.sessions,
        provider: r.provider,
        model: r.model,
        effort: r.effort,
        fresh: r.fresh,
    };
    // A record is given the survey of the project and the folders of the agents' programs.
    let survey = || -> io::Result<serde_json::Value> {
        let survey = qtclean::trim::survey(&request, true)?;
        Ok(serde_json::to_value(survey)?)
    };
    let agents = qtclean::agent::console::folders();
    let given = records::Given {
        survey: &survey,
        agents: &agents,
    };
    let done = records::record(&request, &options, &given, Box::new(io::stderr()))?;
    print(&done.answer)?;
    if done.code != 0 {
        std::process::exit(done.code);
    }
    Ok(())
}
/// The rows the owner ticked, as the app sends them on stdin.
fn chosen() -> io::Result<qtclean::trim::Choice> {
    Ok(serde_json::from_reader(io::stdin().lock())?)
}
/// Text for a model to read, as it is.
fn say(text: &str) -> io::Result<()> {
    use io::Write;
    writeln!(io::stdout().lock(), "{text}")
}
fn print<T: Serialize>(v: &T) -> io::Result<()> {
    line(&mut io::stdout().lock(), v)
}
/// `v` as JSON on a line of its own, handed to the reader at once.
fn line(out: &mut impl io::Write, v: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, v)?;
    writeln!(out)?;
    out.flush()
}
/// `survey --both`: the survey's line as soon as it is ready, then the line `brief` makes. The
/// app stops reading after the first line when that is enough, so a reader gone by the second
/// ends the run without a word. Any other answer that cannot be delivered is an error.
fn both(
    out: &mut impl io::Write,
    survey: &impl Serialize,
    brief: impl FnOnce() -> serde_json::Value,
) -> io::Result<()> {
    line(out, survey)?;
    match line(out, &brief()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        written => written,
    }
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
        Commands::WholePlan { whole, keep } => print(&qtclean::whole::plan(
            &whole.request(&home),
            keep.keep.as_ref(),
        )?),
        Commands::WholeRemove {
            whole,
            keep,
            confirm,
        } => print(&qtclean::whole::remove(
            &whole.request(&home),
            keep.keep.as_ref(),
            &confirm,
            &mut io::stderr(),
        )?),
        Commands::Survey {
            whole,
            tails,
            inside,
            brief,
            both,
        } => {
            let request = whole.request(&home);
            match (inside.is_empty(), brief) {
                (true, false) if both => {
                    let survey = qtclean::trim::survey(&request, tails)?;
                    let brief = || serde_json::json!({"brief": survey.text()});
                    self::both(&mut io::stdout().lock(), &survey, brief)
                }
                (true, false) => print(&qtclean::trim::survey(&request, tails)?),
                (false, false) => print(&qtclean::trim::unfold(&request, &inside)?),
                (true, true) => say(&qtclean::trim::brief(&request, tails)?),
                (false, true) => say(&qtclean::trim::brief_inside(&request, &inside)?),
            }
        }
        Commands::TrimPlan(whole) => {
            print(&qtclean::trim::plan(&whole.request(&home), &chosen()?)?)
        }
        Commands::TrimApply { whole, confirm } => print(&qtclean::trim::apply(
            &whole.request(&home),
            &chosen()?,
            &confirm,
            &mut io::stderr(),
        )?),
        Commands::HistoryRestore(Whole { scope: s, dir }) => {
            let root = qtclean::history::root(&s.report, &s.scan, &s.project, &home)?;
            print(&qtclean::history::restore(
                &root,
                &dir.config,
                &mut io::stderr(),
            )?)
        }
        Commands::Record(recording) => record(recording, &home),
        Commands::Records { dir, report, scan } => {
            let inventory = report.as_deref().zip(scan.as_deref());
            print(&qtclean::records::list(&dir.config, &home, inventory)?)
        }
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
        Commands::Sweep(Sweeping { saved, quiet }) => print(&qtclean::sweep::sweep(
            &saved.report,
            &saved.scan,
            &home,
            quiet,
            &mut io::stderr(),
        )?),
        Commands::SweepApply(Sweeping { saved, quiet }) => {
            use io::Read;
            let input = io::stdin().lock().take(1 << 20);
            let take: qtclean::sweep::Take = serde_json::from_reader(input)?;
            print(&qtclean::sweep::apply(
                &saved.report,
                &saved.scan,
                &home,
                quiet,
                &take.take,
            )?)
        }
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
            guide,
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
                .map(|(p, d)| qtclean::agent::Desk::new(p, d).guided(guide)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, io::Write, rc::Rc};

    /// A reader that takes one line, and then no more.
    #[derive(Clone, Default)]
    struct OneLine(Rc<RefCell<(Vec<u8>, bool)>>);
    impl Write for OneLine {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut read = self.0.borrow_mut();
            if read.1 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            read.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            let mut read = self.0.borrow_mut();
            read.1 = read.0.ends_with(b"\n");
            Ok(())
        }
    }

    /// `survey --both` gives the reader the survey's line before it makes the brief, which waits
    /// here until the reader has stopped; a reader gone by the brief ends the run without a
    /// word.
    #[test]
    fn the_first_line_goes_out_before_the_second_is_made_and_a_reader_may_stop_there() {
        let reader = OneLine::default();
        let read = reader.clone();
        let made = both(
            &mut reader.clone(),
            &serde_json::json!({"survey": 1}),
            || {
                assert_eq!(read.0.borrow().0, b"{\"survey\":1}\n");
                serde_json::json!({"brief": "text"})
            },
        );
        assert!(made.is_ok(), "{made:?}");
        assert_eq!(reader.0.borrow().0, b"{\"survey\":1}\n");
        // Any other answer the reader is gone for, a receipt of a removal among them, is not
        // passed over in silence.
        let lost = line(&mut reader.clone(), &1).unwrap_err();
        assert_eq!(lost.kind(), io::ErrorKind::BrokenPipe);
    }
}
