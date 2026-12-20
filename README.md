# QtClean

QtClean is a native macOS app that cleans up after software development, one project at a time. It is built for machines where coding agents work all day and leave things behind: abandoned worktrees, build generations, dependency installs, Docker volumes, session logs, preview folders and data in `~/Library` that outlives the project that created it.

![The overview: the disk as a waterline, with what was found as sediment under it](docs/overview.png)

Four things set it apart from a disk cleaner:

- **It starts from the project.** Every finding is tied to the project that owns it: its folder, linked Git checkouts, Compose services, bind mounts, local libraries and the Codex and Claude Code sessions that ran there. Shared resources name all their owners.
- **The engine proves, the owner decides, an agent helps.** A Rust engine finds and measures everything without a model. An agent works on top of that inventory: it explains a folder, removes what you decide to remove, archives and removes a whole project, and can shrink a database into a verified smaller copy. What changes anything is shown to you first.
- **Everything is recoverable and recorded.** Files go to the Finder Trash with a receipt. Git worktrees are removed by Git and their branches survive. A project leaves with a verified snapshot or a proven export of its folder and its Docker volumes, or, when you choose to keep nothing, only as far as the Trash. Protected data stays locked until you unlock that one object.
- **A project is settled in a few clicks.** It opens on a board of everything it holds, in groups, with a proposal from the model you chose on top. One press ticks a ready choice, one confirmation carries out the plan, and the receipt says what went where. A project can be squeezed, left as code only, packed into one file under a password, kept as a written record, or removed whole.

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

1. Open the app. **Обзор** shows the disk and **Быстрая очистка**: the ordinary junk of the home folder by group, with the safe part ticked and one button.
2. Open a project in the sidebar. Projects are ordered by the size of their leftovers. A project opens on **Разбор**, its board, and the model's quick look arrives a few seconds later.
3. Press **Принять предложение**, or a ready choice (**Сжать**, **Только код**), or tick groups and rows yourself. A row has a checkbox when it may go, a lock when the data is protected, or the reason it cannot go now.
4. Press **Убрать выбранное**. One sheet shows the plan step by step and what stays; one confirmation carries it out; the receipt lists what went to the Trash, what was removed without it and what stayed.
5. **Следующий проект** (⌘]) opens the next project that is not settled yet.

The project terminal is there for what a board cannot decide ("what is in this folder", "which of these dumps is the newest") and for the ready-made commands in its **Команды** menu.

## A project on its board

![A project on its board: groups with ticks, the model's proposal on top](docs/board.png)

The board is the engine's survey of one project. Nothing on it comes from a model.

| Group | What it holds | What a tick does |
| --- | --- | --- |
| Сборки и зависимости | `target`, `node_modules`, `.next`, test output: what a build or an install brings back | To the Trash |
| Рабочие копии Git | Linked checkouts of the repository | A clean, merged one is removed by Git; one with unsaved work is locked and goes to the Trash, its branch stays |
| История Git | The Git store | Packed without loss; or, behind a lock, cut down to the latest snapshot of every branch and tag |
| Следы агентов | Session logs of Codex and Claude Code, files agents left in the folder | To the Trash; logs are locked, and a folder of logs that another working folder shares stays |
| Резервные копии и восстановление | Dumps, backups, migration and recovery material | Locked: you decide each |
| Локальные материалы | What lies outside Git and the engine does not recognize; a folder unfolds into what is inside | To the Trash; a folder with keys or settings inside is locked |
| Docker | The project's containers, volumes and images | For information: they go with the whole project or from the Docker page |
| Хвосты вне папки | Leftovers in `~/Library` and `~/.config` found by the project's name | To the Trash |

A row is in one of three states. **Free** goes when ticked. **Locked** goes only when you press that row's lock: no ready choice, no group tick, no model and no agent opens it. **Held** cannot go now and says what holds it: a running process, a repository inside, a Git operation in progress.

Under the groups the board says what stays whatever you tick: the code and documents under Git, new files Git does not know yet, settings and keys outside Git. The group sizes are a breakdown, every byte counted once.

**Сжать** ticks what loses nothing: builds, clean checkouts, packing the store. **Только код** ticks everything that is free. **Убрать целиком…** leads to the removal of the whole project with its Docker objects. A run can be stopped at any moment: the engine finishes the step in hand, and the receipt says after which step it stopped and what was not done.

### The Git history

Packing rewrites the store's packs and drops what nothing reaches and what was discarded more than a week ago (`amend`, `reset`); every commit that a branch, a tag or a stash reaches stays.

Cutting leaves the files and the commit ids as they are and keeps only the latest snapshot of every branch and tag; `git log` then shows one commit. The engine cuts only when the history provably stays somewhere: on the server, when every branch and tag is pushed and the server answers, or in the archive, where it first puts a bundle of the whole history and reads it back. **Вернуть историю** brings it all back from there.

### The quick look

When a project's board is on screen, QtClean asks the model chosen in the settings once. The engine's text of the survey is the question: names, sizes, dates, states and the Git facts, no file contents. The answer has a fixed shape: what the project is to you now, which outcome fits, what to cut in every group and why, and up to three things that deserve your own eyes. It is kept until the project changes, so opening the project again asks nothing. Accepting it ticks free rows only, and only rows the model saw.

On the bench fixture (Claude Opus, low effort) the first words arrive after 3 s and the whole answer after 7 s, for about $0.05 at list price. **Предлагать разбор при открытии проекта** in the settings turns it off.

## Quick clean

**Быстрая очистка** on the overview is for what is not tied to a project.

| Group | How it goes |
| --- | --- |
| Caches of tools, of applications and of browsers, logs, Xcode's derived data | Deleted at once: programs make them again |
| Docker's build cache | Deleted at once by Docker's own prune; never ticked for you |
| Installers and disk images, downloads, Mail's saved attachments, screenshots | To the Trash |
| The Trash | Emptied after a confirmation that names what is in it |

The first selection is the safe part: what the engine's catalog knows as a cache, less the caches of applications that are running. What you untick stays unticked, also after a run and a relaunch. A group's tick on the card never takes more than that safe part; anything beyond it is ticked row by row on the page, where each row says what it is.

The engine checks everything again at the press: a cache that its program has open stays, and the Trash is emptied only if it still holds exactly what the confirmation named.

Without Full Disk Access the look does not touch Desktop, Documents, Downloads or other applications' containers, so macOS asks for nothing by itself; those groups read **не проверялось** until you press **Проверить**.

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
| Tool stores | 40 caches such as pnpm, uv, Homebrew, Gradle, Playwright, Hugging Face, Ollama | Quick clean from the overview, or inspect and pick |
| Outside the project | Entries in `~/Library` and `~/.config` named after the project's package or bundle identifier | Proposed by the agent, confirmed by you |
| A whole project | Its folder, Compose containers, volumes, images, networks, worktrees, leftovers and session logs | Remove after one confirmation of the whole plan, with a snapshot, a proven export or nothing kept |
| Your own files | The largest files by kind; exact copies by SHA-256, with hard links and APFS clones told apart | Send one file to the Trash; a copy goes only while the one that stays is identical |
| Git history | The store's size, what is pushed, whether a server or the archive can hold the history | Pack without loss; cut to the latest snapshots and bring back |
| The home folder | Caches by a built-in catalog, logs, installers, downloads, screenshots, the Trash, Docker's build cache | Quick clean from the overview |

Sizes are allocated blocks with hard links counted once per row. A parent and its child, shared Docker layers and the Docker VM image overlap, so rows are not added together. Files in the Trash keep using disk space until you empty it.

## Safety model

The engine stops the accidents you cannot see from the list:

- source files tracked by Git stay; remove them with Git;
- an object used by a running process or held by a running container stays;
- anything outside the scanned inventory and the standard leftover locations stays;
- protected data (backups, databases, recovery material, histories) stays until you unlock that one object;
- a whole project leaves after its folder and its Docker volumes are in the archive and the snapshot is verified, or with an export that is proven again at that moment; when you choose to keep nothing, only the folder moves, to the Trash, and its Docker objects stay.

It tells you, without blocking, when a stopped container still declares the folder, when a folder holds a nested Git repository, when several projects share the object and when the object lies outside the project folder.

Every confirmation carries a token bound to what the inventory says about ownership, the path, the file's identity and the unlock. The engine checks everything again before it moves anything. A changed object is refused. A refresh that found the same things at the same places keeps your selection valid.

### Whether another project depends on this one

Before a whole project leaves, the engine looks at the manifests of the other projects in the inventory. This is evidence, not a guarantee, and the plan says so:

- **What a parsed manifest proves blocks the plan.** A `package.json` or a `Cargo.toml` of another project that names a path into this folder: dependency sections, `resolutions`, `overrides`, `[patch]`, `[replace]`, workspace members.
- **What a text only mentions is shown to you.** A path into this folder in any other manifest-like file (compose files, requirements files, `Pipfile`, `Podfile`, `Gemfile`, `pubspec.yaml`, `tsconfig*.json`, `.gitmodules`, an Xcode project and more) is a caution that names the file and quotes the mention. You decide, and the confirmation is bound to the list: a mention that appears after you saw the plan refuses it.
- **The plan states what was checked:** how many manifests were searched, how many could not be read, and whether the inventory that listed them had limits.

What it cannot see: a path held in a variable that stands for the whole folder, a path a tool resolves from somewhere other than the manifest's folder, a manifest the inventory did not list (deeper than its depth limit, inside folders it skips, created after the check), build scripts and code, a running service, a symbolic link from elsewhere. A whole project goes to the Trash, into a verified snapshot or into a proven export, so a dependency found afterwards costs a restore, not the data.

## The agent

The agent runs through a coding-agent CLI you already use. Claude Code is the default; Codex is supported. Nothing needs configuring: QtClean starts the CLI with your existing login, the instructions from `mac/Agent/project.md`, the ready-made procedures from `mac/Agent/playbooks/`, and one MCP server scoped to the open project. Your plugins, hooks and other MCP servers are switched off for that session. Model, effort and access are chosen in the settings.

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
| `survey` | | The project's board as text: groups and rows with a short id, size, state and the engine's reason |
| `trim` | `rm -rf`, `git worktree remove`, `git gc` | The plan for the named rows, and with `apply` that plan carried out after one confirmation |
| `propose` | | Puts a proposal on the project's board: what to cut and what to leave, each with a reason |
| `playbook` | | A ready-made procedure: `squeeze`, `code-only`, `worktrees`, `history`, `backups`, `deep` |

The terminal's **Команды** menu sends one of six ready-made procedures: squeeze the project, leave code only, clear the working copies, look at the Git history, find redundant backups, take a deeper look. The agent loads the procedure's text with `playbook` and follows it.

The agent also has a shell and can read files inside the project. Inspection runs at once. Anything that changes state appears in the app word for word, with **Разрешить**, **Разрешать до конца диалога** and **Отклонить**. Removing a whole project is always confirmed by you in person, whatever the access setting. So is a plan that opens a lock, takes a snapshot, cuts the Git history or has more than 30 steps. With access set to **без подтверждений**, `trash` moves a locked object once you decided so in the dialog.

Every dialog is saved and can be read after the terminal is closed. Under each answer the terminal shows its time, tokens and cost; the settings show the totals by project and by model, and how much of the subscription's five-hour and seven-day windows is used.

To connect another MCP client to the same inventory, copy the configuration from the settings (**Данные**).

## The archive

QtClean keeps an archive in a [restic](https://restic.net) repository: compressed, deduplicated and verifiable. A snapshot holds a project folder without what a build or an install restores, and its Docker volumes as streams. The password lives in the Keychain, or you choose none. The repository is a folder, which may be on an external disk.

    qtclean vault setup --config DIR --repo ~/Backups/QtClean --password keychain
    qtclean vault backup --config DIR --project ~/Work/app --volume app_pgdata
    qtclean vault snapshots --config DIR
    qtclean vault restore --config DIR --snapshot ID --original

On this repository's own `src` and `target` (1.1 GB, 5,981 files) a first snapshot took 6 s and 247 MB; a second one of the unchanged folder added nothing.

### One file to carry away

**Выгрузить…** packs a project into one file under a password you type for that export: a restic repository in a `.tar`, with a note beside it that says what is inside, records the file's SHA-256 and tells how to bring the project back, in QtClean or by hand with `tar` and `restic`. The password is kept nowhere.

    qtclean vault export --config DIR --project ~/Work/app --to ~/Documents/QtClean/Выгрузки
    qtclean vault import --file app-2026-12-19.qtclean.tar --list
    qtclean vault import --file app-2026-12-19.qtclean.tar --to ~/Work/app-restored

On a project of 289 MB in 5,011 files an export took 8 s and gave a 164 MB file; the import took 3 s and matched the source file by file.

### What stands in for a project before it goes

Removing a whole project asks what to keep first: a verified snapshot in the archive, a proven export, or nothing. An export is proven again at the moment of removal: it must be of this folder, the project and its Docker volumes must not have changed since, and the file must still match its SHA-256. With nothing kept, only the folder and the linked checkouts move, to the Trash, and the project's Docker objects stay where they are.

## Records

A record is what stays of a project you no longer keep: what it was, what was built, how it was structured, the decisions worth carrying to another project, how coding agents were used in it and what had to be rewritten, the mistakes and what they cost. **Записка…** has it written by QtArchitect, a separate tool of the same author that QtClean runs when it is installed, with the model you pick in the sheet. It reads the code, the Git history, the documents and notes (the ignored and hidden ones too) and, if you leave the tick on, the session logs of this project, from which only your own prompts and the agents' closing answers are read. Every statement carries a reference to a line, a commit or a session turn; a statement whose reference does not resolve is dropped.

Records are Markdown files in `~/Documents/QtClean/Записки`, listed on the **Записки** page. On this repository with three session logs a record took about a minute and $0.35 at list price (Claude Sonnet, medium effort): 34 statements, none dropped. **Только запись** makes the record and then offers to remove the project, and only after a record that is whole and newer than the project's last change.

## Build

Requirements: macOS 14 or later, Rust via rustup, Apple Command Line Tools with Swift 6.2 or newer. Optional: `restic` for the archive and for exports, Docker Desktop, the Claude Code CLI, QtArchitect for records.

    scripts/build-macos.sh
    open build/QtClean.app

The embedded terminal comes from the Qtbar project, a private repository. With access to it, place the Qtbar checkout next to QtClean or set `QTBAR_SOURCE_ROOT`. Without it the engine still builds and works from the command line. The build is signed with a self-signed certificate that the script creates once in its own keychain, so macOS keeps Full Disk Access between builds; switch it on once in the settings (**Доступ**). A distribution build needs your own signing identity, an App Group and notarization.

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
    cargo run --release -- survey --report last.json --scan SCAN_ID --project PROJECT_ID --config DIR
    cargo run --release -- survey --report last.json --scan SCAN_ID --project PROJECT_ID --config DIR --brief
    cargo run --release -- sweep --quiet
    cargo run --release -- record --probe --config DIR

`survey` prints a project's board; with `--brief`, as the text a model gets; with `--both`, the board first and then that text, from one look at the project. `trim-plan`, `trim-apply`, `whole-plan`, `whole-remove`, `sweep-apply` and `history-restore` are what the app calls around your confirmation: a plan comes with a token, and only that token carries it out.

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

## How it was built

QtClean was written with coding agents under one person's direction. What keeps that honest is in the repository and in how the work went:

- **A specification first.** Every part began as a written specification: its contract, its limits and what counts as done.
- **An implementer, then an independent reviewer.** One agent built the part in a Git worktree of its own. A second agent was given the diff and not the implementer's reasoning, and looked for defects; the rounds repeated until nothing serious was left. Reviews caught, among other things, a listing that could show another project's session logs, an export accepted for a project that had changed since, an import destination taken from an untrusted manifest, and a paid question to a model about a project the owner had already left. Three rounds on the check for dependent projects showed that it promised more than reading text can prove; it was rebuilt to state its evidence and its limits instead.
- **Mechanical gates.** `cargo fmt`, `clippy` with warnings as errors for macOS and Linux, the engine's tests, a structure linter, and native contracts that drive the app headless and render every screen.
- **A real machine before a release.** A read-only pass over every project of one Mac's inventory. For 0.8 that was 161 projects: a board opens in 0.7 s at the median and in about 5 s at most, and a plan to remove a whole project is ready in 1.5 s at the median. The pass found what no test had: a manifest with a trailing comma in somebody else's project that blocked every whole removal, and a folder of projects whose board took 80 seconds to open.
- **The model is limited by the engine, not by the prompt.** Nothing is removed on a model's word: see the safety model above.

## License

MIT
