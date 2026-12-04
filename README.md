# QtClean

QtClean is a native macOS app that cleans up after software development, one project at a time. It is built for machines where coding agents work all day and leave things behind: abandoned worktrees, build generations, dependency installs, Docker volumes, session logs, preview folders and data in `~/Library` that outlives the project that created it.

Three things set it apart from a disk cleaner:

- **It starts from the project.** Every finding is tied to the project that owns it: its folder, linked Git checkouts, Compose services, bind mounts, local libraries and the Codex and Claude Code sessions that ran there. Shared resources name all their owners.
- **The engine proves, the owner decides, an agent helps.** A Rust engine finds and measures everything without a model. It proves what is safe to regenerate. For the rest it lists the contents and lets you choose. An agent does the work on request: it explains a folder, finds related leftovers outside the project, removes what you decide to remove and can shrink a database into a verified smaller copy. Every change it makes is shown to you first, unless you gave it standing permission.
- **Everything is recoverable and recorded.** Files go to the Finder Trash with a receipt. Git worktrees are removed by Git and their branches survive. Docker objects need fresh proof from the engine. Protected data stays locked until you unlock that one object.

The interface is in Russian.

## How a cleanup goes

1. Press **Проверить**. The engine inventories your project roots, tool caches, agent data and the local Docker engine. On a machine with 160 projects this takes about 40 seconds.
2. Open a project in the sidebar. Projects are ordered by the size of their leftovers.
3. Tick what you want gone. A folder unfolds into its children with sizes and dates. A row has a checkbox when the move is allowed, a lock when the data is protected, or a mark with the reason it cannot move.
4. Press **В Корзину**, or ask the agent to review the selection first. It checks each object against the engine's evidence and proposes related leftovers, unticked.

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
| Tool stores | 40 caches such as pnpm, uv, Homebrew, Gradle, Playwright, Hugging Face, Ollama | Inspect, pick, send to Trash |
| Outside the project | Entries in `~/Library` and `~/.config` named after the project's package or bundle identifier | Proposed by the agent, confirmed by you |

Sizes are allocated blocks with hard links counted once per row. A parent and its child, shared Docker layers and the Docker VM image overlap, so rows are not added together. Files in the Trash keep using disk space until you empty it.

## Safety model

The engine stops the accidents you cannot see from the list:

- source files tracked by Git stay; remove them with Git;
- a registered project root moves only through the whole-project check (clean tree, pushed commits, no stash, no dependents);
- an object used by a running process or held by a running container stays;
- anything outside the scanned inventory and the standard leftover locations stays;
- protected data (backups, databases, recovery material, histories) stays until you unlock that one object.

It tells you, without blocking, when a stopped container still declares the folder, when a folder holds a nested Git repository, when several projects share the object and when the object lies outside the project folder.

Every confirmation carries a token bound to the scan, the path, the file's identity and the unlock. The engine checks everything again before it moves anything. A changed object is refused.

## The agent

The agent runs through a coding-agent CLI you already use. Claude Code is the default; Codex is supported. Nothing needs configuring: QtClean starts the CLI with your existing login, a system prompt from `mac/Agent/project.md`, and one MCP server scoped to the open project. Your plugins, hooks and other MCP servers are switched off for that session. Model and effort are chosen in the settings menu.

The point of the pairing is economy. The engine has already found, measured and linked everything, so the agent starts from ready facts and spends its tokens on judgement and action, not on `du` and `find`.

The MCP server gives the agent names, sizes, dates, ownership links, a live Docker check, your current selection and the leftover search. With Claude Code the agent also has a shell and can read files inside the project. Inspection runs at once. Anything that changes state appears in the app word for word, with **Разрешить**, **Разрешать до конца диалога** and **Отклонить**. Files leave through the agent's `trash` tool, which uses the same engine checks, the Finder Trash and the journal as your own clicks.

The settings menu sets the agent's access: read only, confirm every change (the default), or no confirmation.

To connect another MCP client to the same inventory, copy the configuration from **Параметры → Обмен данными**.

## Build

Requirements: macOS 14 or later, Rust via rustup, Apple Command Line Tools with Swift 6.2 or newer.

    scripts/build-macos.sh
    open build/QtClean.app

The embedded terminal comes from the Qtbar project. Place the Qtbar checkout next to QtClean or set `QTBAR_SOURCE_ROOT`. The bundle is signed ad hoc for local use. A distribution build needs your own signing identity, App Group and notarization.

## Command line

The engine is a single binary that prints JSON.

    cargo run --release -- scan
    cargo run --release -- scan --root ~/Work --workspace-only --no-docker
    cargo run --release -- contents --report last.json --scan SCAN_ID --path ~/Work/app/.runtime
    cargo run --release -- tails --report last.json --scan SCAN_ID --project PROJECT_ID
    cargo run --release -- choices --kind cargo --path ~/Work/app/target --days 3 --build-status

The library builds on Linux for inventory. Moving to the Trash is implemented for macOS.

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

Load an extra catalog from the app's settings menu or with `--rules`. A rule adds a finding. What may be removed automatically is decided by the built-in adapters, never by a rule.

## Development

    cargo fmt --all --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    deslop-please
    scripts/build-macos.sh
    scripts/check-native.sh

`deslop-please` is a structural linter for Rust. The native contracts decode the wire format, render the main screens off screen and move disposable fixtures to the Finder Trash and back with the real engine. Checks that call a real agent are opt-in through environment variables named in the test sources under `mac/Tests`.

The Rust library owns discovery, measurement, evidence and every check before an operation. The CLI is the boundary: SwiftUI calls one command and reads one JSON answer. The app owns presentation, selection and the journal in `~/Library/Application Support/QtClean`.

## License

MIT
