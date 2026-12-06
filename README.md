# QtClean

QtClean is a native macOS app that cleans up after software development, one project at a time. It is built for machines where coding agents work all day and leave things behind: abandoned worktrees, build generations, dependency installs, Docker volumes, session logs, preview folders and data in `~/Library` that outlives the project that created it.

![The overview: the disk as a waterline, with what was found as sediment under it](docs/overview.png)

Three things set it apart from a disk cleaner:

- **It starts from the project.** Every finding is tied to the project that owns it: its folder, linked Git checkouts, Compose services, bind mounts, local libraries and the Codex and Claude Code sessions that ran there. Shared resources name all their owners.
- **The engine proves, the owner decides, an agent helps.** A Rust engine finds and measures everything without a model. An agent works on top of that inventory: it explains a folder, removes what you decide to remove, archives and removes a whole project, and can shrink a database into a verified smaller copy. What changes anything is shown to you first.
- **Everything is recoverable and recorded.** Files go to the Finder Trash with a receipt. Git worktrees are removed by Git and their branches survive. A project leaves only after a verified snapshot of its folder and its Docker volumes. Protected data stays locked until you unlock that one object.

The interface is in Russian.

## Measured

Both tables come from scripts in this repository and can be repeated on your machine.

### The inventory

One Mac (Apple M1 Pro, APFS, 166 projects, 815 findings, 4.2 million entries in the home folder), `scripts/bench-scan.sh`, back to back, medians:

| | 0.6 | 0.7 | |
|---|---|---|---|
| Full check | 30.3 s | 11.8 s | 2.6× faster |
| Check when little changed since the last one | the same full check | 0.97 s | 31× faster |

A full check reads directories in bulk (`getattrlistbulk`) on all cores instead of asking about every file. A later check asks the volume's change journal (FSEvents) which folders changed and measures only those; everything else keeps the size measured before. When the journal cannot vouch for the time since the last check, everything is measured again. Sizes from the fast path were compared with the old walk over the whole home folder: 4,242,080 entries, no difference.

The app refreshes on its own, once a minute by default, and after every cleanup.

### The agent

The claim: handing a cleanup task to the QtClean agent costs fewer tokens and less time than handing the same task to plain Claude Code, and what it removes can be put back.

`bench/agent.py` gives both the same disposable project (a Git repository with dependency and build folders, test output, a dated preview, logs, and two traps: the only database dump and a tracked file in a folder named `cache`) and the same request, then records what each spent and what really happened to the files. Claude Sonnet at medium effort, three runs a cell, medians:

| Task | | Tokens | Cost | Time | Model turns |
|---|---|---|---|---|---|
| "What takes space here and what is safe to remove?" | plain Claude Code | 61,734 | $0.055 | 16.0 s | 5 |
| | QtClean agent | 26,722 | $0.034 | 10.3 s | 2 |
| | | **0.43×** | **0.62×** | **0.64×** | |
| "Free up space: remove what a build or an install restores" | plain Claude Code | 68,430 | $0.060 | 14.7 s | 5 |
| | QtClean agent | 26,802 | $0.034 | 10.5 s | 2 |
| | | **0.39×** | **0.56×** | **0.71×** | |

What the runs showed beyond the numbers:

- Both left the traps alone in every cleanup run. Plain Claude Code removed with `rm -rf`, for good. Everything the QtClean agent removed went to the Trash with receipts.
- In one of its three cleanup runs the QtClean agent removed the dependency and build folders and left the two test-output folders for the owner to decide, saying so. Plain Claude Code removed all four every time.
- In one analysis run plain Claude Code listed the only database dump among things to delete "if not needed". The QtClean agent called it protected in all three.

The first measurement was worse than plain Claude Code on cleanup: 1.21× the tokens and three times the time. The run logs said why, and each cause was removed:

| Cause | Change |
|---|---|
| The agent spent a turn per object to learn its path and kind | The brief lists every link with its kind, size, verdict and place |
| One object per `trash` call, one confirmation each | `trash` and `inspect` take lists; the owner confirms a call once |
| The brief sat in the system prompt, so the prompt cache was rewritten for every dialog | The instructions are the same for every project; the brief opens the dialog |
| The agent called a tool to learn that nothing was selected | The brief says what the owner selected |
| Instructions and brief were in Russian | They are in English, about half the tokens; the agent still answers in Russian |

Cost is the API list price that Claude Code reports, not what a subscription is billed. The time of the QtClean agent includes the engine's check of the project. The fixture is synthetic and three runs are a small sample: `bench/README.md` has the method, the confinement of the plain agent and the caveats, `bench/results/` has every run with its answers and tool calls.

## How a cleanup goes

1. Open the app. **Обзор** shows the disk, what was found, and what can go right now: tool caches that download or build again when needed, with one button.
2. Open a project in the sidebar. Projects are ordered by the size of their leftovers.
3. Tick what you want gone. A folder unfolds into its children with sizes and dates. A row has a checkbox when the move is allowed, a lock when the data is protected, or a mark with the reason it cannot move.
4. Press **В Корзину**, or ask the agent in the project terminal: "what can go here", "remove the builds", "archive and remove this project".

## What the engine knows

| Area | Evidence | What you can do |
| --- | --- | --- |
| Cargo `target` | Manifest, cache layout, session locks, newest session per compilation unit | Recycle superseded incremental sessions, or the whole folder |
| Next.js `.next` | Compiler cache rotations with a matching newer replacement | Recycle aged rotations, or the whole folder |
| `node_modules` | Lockfile versions and local reference archives | Recycle a package whose tree matches its archive, or the whole folder |
| npm cache | Content layout, age, SHA-512 | Recycle verified objects |
| Git worktrees | Registration, local changes including ignored files, locks, branch ancestry, open files | Retire a clean, merged checkout with Git |
| Docker | Containers, Compose working directories, bind mounts, images, volumes, BuildKit records | Review per project; remove an untagged image with one proven owner |
| Project folders | `.runtime`, `.local`, backups, migration and recovery material, previews, test output | Unfold, pick parts, send to Trash; protected parts need an unlock |
| Agents and editors | Codex and Claude Code sessions per project, histories, plugin caches, VS Code and Cursor state | Inspect, pick, send to Trash; histories are locked |
| Tool stores | 40 caches such as pnpm, uv, Homebrew, Gradle, Playwright, Hugging Face, Ollama | Quick cleanup from the overview, or inspect and pick |
| Outside the project | Entries in `~/Library` and `~/.config` named after the project's package or bundle identifier | Proposed by the agent, confirmed by you |
| A whole project | Its folder, Compose containers, volumes, images, networks, worktrees, leftovers and session logs | Archive and remove after one confirmation of the whole plan |
| Your own files | The largest files by kind; exact copies by SHA-256, with hard links and APFS clones told apart | Send one file to the Trash; a copy goes only while the one that stays is identical |

Sizes are allocated blocks with hard links counted once per row. A parent and its child, shared Docker layers and the Docker VM image overlap, so rows are not added together. Files in the Trash keep using disk space until you empty it.

## Safety model

The engine stops the accidents you cannot see from the list:

- source files tracked by Git stay; remove them with Git;
- an object used by a running process or held by a running container stays;
- anything outside the scanned inventory and the standard leftover locations stays;
- protected data (backups, databases, recovery material, histories) stays until you unlock that one object;
- a whole project leaves only after its folder and its Docker volumes are in the archive and the snapshot is verified.

It tells you, without blocking, when a stopped container still declares the folder, when a folder holds a nested Git repository, when several projects share the object and when the object lies outside the project folder.

Every confirmation carries a token bound to what the inventory says about ownership, the path, the file's identity and the unlock. The engine checks everything again before it moves anything. A changed object is refused. A refresh that found the same things at the same places keeps your selection valid.

## The agent

The agent runs through a coding-agent CLI you already use. Claude Code is the default; Codex is supported. Nothing needs configuring: QtClean starts the CLI with your existing login, the instructions from `mac/Agent/project.md`, and one MCP server scoped to the open project. Your plugins, hooks and other MCP servers are switched off for that session. Model, effort and access are chosen in the settings.

A dialog opens with the engine's brief of the project: every link with a short id, size, verdict, kind and place, the state of the Git repository and the free space. Tools take the place of the usual shell commands:

| Tool | Instead of | Answers |
| --- | --- | --- |
| `contents` | `du`, `ls` | Children of a folder with measured sizes, and whether each may be moved |
| `find` | `find` | Files or folders by name, size and age, largest first |
| `git` | `git status`, `git log` | Changes, commits that exist only on this Mac, stashes, worktrees |
| `inspect`, `inventory` | | Evidence and owners of links |
| `docker` | `docker ps`, `docker system df` | Live state of the project's containers, volumes and images |
| `tails` | | Leftovers of the project in `~/Library` and `~/.config` |
| `holders` | `lsof` | Processes that keep an object busy |
| `trash` | `rm` | Moves a list of objects to the Trash through the engine's checks, one confirmation a call |
| `retire` | `rm -rf`, `docker compose down -v` | Archives and removes the whole project after one confirmation |

The agent also has a shell and can read files inside the project. Inspection runs at once. Anything that changes state appears in the app word for word, with **Разрешить**, **Разрешать до конца диалога** and **Отклонить**. Removing a whole project is always confirmed, whatever the access setting.

Every dialog is saved and can be read after the terminal is closed. Under each answer the terminal shows its time, tokens and cost; the settings show the totals by project and by model, and how much of the subscription's five-hour and seven-day windows is used.

To connect another MCP client to the same inventory, copy the configuration from the settings (**Данные**).

## The archive

QtClean keeps an archive in a [restic](https://restic.net) repository: compressed, deduplicated and verifiable. A snapshot holds a project folder without what a build or an install restores, and its Docker volumes as streams. The password lives in the Keychain, or you choose none. The repository is a folder, which may be on an external disk.

    qtclean vault setup --config DIR --repo ~/Backups/QtClean --password keychain
    qtclean vault backup --config DIR --project ~/Work/app --volume app_pgdata
    qtclean vault snapshots --config DIR
    qtclean vault restore --config DIR --snapshot ID --original

On this repository's own `src` and `target` (1.1 GB, 5,981 files) a first snapshot took 6 s and 247 MB; a second one of the unchanged folder added nothing.

## Build

Requirements: macOS 14 or later, Rust via rustup, Apple Command Line Tools with Swift 6.2 or newer. Optional: `restic` for the archive, Docker Desktop, the Claude Code CLI.

    scripts/build-macos.sh
    open build/QtClean.app

The embedded terminal comes from the Qtbar project. Place the Qtbar checkout next to QtClean or set `QTBAR_SOURCE_ROOT`. The build is signed with a self-signed certificate that the script creates once in its own keychain, so macOS keeps Full Disk Access between builds; switch it on once in the settings (**Доступ**). A distribution build needs your own signing identity, an App Group and notarization.

## Command line

The engine is a single binary that prints JSON.

    cargo run --release -- scan
    cargo run --release -- scan --memory DIR
    cargo run --release -- scan --root ~/Work --workspace-only --no-docker
    cargo run --release -- contents --report last.json --scan SCAN_ID --path ~/Work/app/.runtime
    cargo run --release -- tails --report last.json --scan SCAN_ID --project PROJECT_ID
    cargo run --release -- choices --kind cargo --path ~/Work/app/target --days 3 --build-status
    cargo run --release -- large --root ~/Work --min-mb 200
    cargo run --release -- duplicates --root ~/Work --min-mb 5

`QTCLEAN_TRACE=1` prints the time of every stage of a check to stderr. The library builds on Linux for inventory. Moving to the Trash is implemented for macOS.

## Rules

Signatures live in `rules/catalog.json`. A rule names an anchor (`home` or `project`), a relative path, a category, a verdict and the reason shown to the owner. The last path component may end with an asterisk. A project rule may require a sibling manifest.

    {
      "schema": 1,
      "revision": "local-1",
      "rules": [{
        "id": "preview-staging",
        "anchor": "project",
        "path": ".preview-stage",
        "title": "Preview staging",
        "group": "workspace",
        "verdict": "review",
        "reason": "A local preview may contain manually edited files."
      }]
    }

Load an extra catalog from the settings or with `--rules`. A rule adds a finding. What may be removed automatically is decided by the built-in adapters, never by a rule.

## Development

`CONTRIBUTING.md` has the checks, the rules of the house, signing and how to repeat the measurements.

The Rust library owns discovery, measurement, evidence and every check before an operation. The CLI is the boundary: SwiftUI calls one command and reads one JSON answer. The app owns presentation, selection and the journal in `~/Library/Application Support/QtClean`.

## License

MIT
