# QtClean

QtClean is a native, project-first macOS inspector for development leftovers. Open a project to explore its builds, dependency installations, Git checkouts, Docker services and agent sessions. Select individual objects across projects and review their exact effects before starting cleanup. The interface is in Russian.

## Run on macOS

The app targets macOS 14 or later. Building requires Rust via rustup and Apple Command Line Tools with a macOS 14+ SDK and Swift 6.2 or newer. Place the Qtbar source checkout next to QtClean or set `QTBAR_SOURCE_ROOT` to its path. CI can specify `QTBAR_SOURCE_REPOSITORY`, `QTBAR_SOURCE_REF` and a read token for a private checkout. The build uses the development toolchain pinned in this repository.

    scripts/build-macos.sh
    open build/QtClean.app

Choose **Проверить** to inventory the configured roots. Each project opens with a live Qtbar terminal above **Все связи**. The list shows size, project ownership and protection. **Можно очистить** lists the individual paths that currently pass the engine rules and owner holds. Each checkbox adds one item to the queue. **Выбрать** adds the verified suggestion in one press. The project menu has session history, the detailed proposal and the whole-project check. Date menus sort by age or size.

**Docker** groups resources by the projects that own them, with shared and unassigned resources shown separately. **Технический состав** opens the full engine inventory. Within a project, **Проверить с Sol** reads fresh Compose and container relationships. **Проект целиком** checks whether the primary checkout can move to Finder’s Trash. The engine checks for ignored and uncommitted files, local-only commits, stashes, linked checkouts, protected data, live processes, Docker mounts and known manifest consumers. A held project still offers individually verified cleanup actions.

The progress display supports stopping after the current object. The journal records successful operations, the executor and the Finder receipt when available. Files in the Trash occupy disk space until Finder empties it.

Add **Диск и проверка QtClean** in the macOS widget gallery. The widget measures free space on its own volume. A manual scan requests a timeline refresh. Clicking the widget opens the saved report. The bundle uses a local ad-hoc signature for development. Distribution signing, a team-owned App Group, provisioning and notarization belong to a public release.

## Coverage

| Source | Evidence | Available action |
| --- | --- | --- |
| Cargo | Manifest, cache signature, ignored target, tracked-file check, compiler files and session locks | Preview and recycle older completed incremental sessions. Keep the newest session per compilation unit. |
| npm | Fixed SHA-512 cache layout, age, content digest and filesystem identity | Preview and recycle verified objects. Packages may need downloading again. |
| Git worktrees | Registered primary and linked checkouts, local changes including ignored files, locks, open files, submodules, branch ancestry and Docker binds | Retire one verified clean, merged checkout with Git. Its branch survives. |
| Docker | All running and stopped containers, Compose working directory, bind mounts, image IDs, named volumes and BuildKit records | Review per-project ownership with Sol. An eligible untagged image requires one proven Compose owner and a fresh per-object approval. Unattributed BuildKit entries, volumes and containers stay available for inspection. |
| Next.js | Ignored webpack compiler cache, build profile, pack filename, age and identity | The project proposal includes aged rotations with a matching newer replacement. An index and unproven shards are labeled separately. |
| Node installations | Package directories, lockfile versions, installed sizes and local SHA-512 reference archives | Inspect packages. Recycle a selected package only after comparing the entire installed tree with the local archive. A subsequent build can require dependency installation. |
| Local libraries | Cargo path dependencies, workspace dependencies and patches, npm local file and link specifications | Show the consuming projects and preserve shared resources. |
| Other tool stores | Signatures for SwiftPM, Go, uv, pnpm, Homebrew, browser binaries and other developer tools | Inspect and reveal. |
| Project and agent leftovers | Runtime staging, preview workspaces, audit packages, hidden project data, backup and recovery directories, agent histories | Inspect sizes and provenance. Preserved data carries a separate status. |

Per-row sizes on Unix are allocated blocks with hard links deduplicated inside the row. Parent folders, worktrees, shared layers and the Docker VM can overlap. The app displays individual measurements. APFS clones, snapshots and retained Trash can affect the eventual free space. A partial measurement shows a lower bound.

The default project roots are available directories among ~/Work, ~/.codex/worktrees, ~/.claude/worktrees and ~/.cursor/worktrees. A selected root replaces those defaults. The scanner bounds discovery to eight levels and 120,000 directories, skips dependency and data trees, and reports limited coverage. Folder measurements stay on one filesystem and share traversal across nested findings. Git checks use local history. Remote branch state and the owner's plans require separate evidence.

## Command line

    cargo run --locked --release -- scan --quick
    cargo run --locked --release -- scan --root /path/to/projects
    cargo run --locked --release -- scan --root /path/to/projects --workspace-only
    cargo run --locked --release -- choices --kind cargo --path /path/to/project/target --days 3 --build-status
    cargo run --locked --release -- project-docker --report last.json --scan SCAN_ID --project PROJECT_ID
    cargo run --locked --release -- choices --kind dependency --path /path/to/project/node_modules --days 3

The native client uses the per-object choices and captures one receipt per completed operation. A preview token binds the resource, its identity and evidence. The engine checks current state again before applying it. The original batch commands `plan` and `apply` remain available for Cargo and npm callers. Their preview contains up to 24 entries.

Ownership follows the deepest registered checkout or enclosing project manifest. Linked checkouts resolve to their primary project even when stored in another directory. A resource can belong to several projects through container mounts. Compose project labels can provide a link when the running or stopped containers establish a unique directory. BuildKit records without provenance remain in the Docker browser. The session reader uses the local Codex SQLite index and filesystem metadata. A session's working directory establishes where it ran. Its log and registered checkout, when available, have explicit links.

## Extend the rules

The bundled signatures live in rules/catalog.json. An additional local JSON catalog can be selected in the app or passed with --rules. Each rule names an anchor, a relative path, a category, a verdict and an explanation. The final path component can end with an asterisk. A project rule can require a sibling manifest via marker. A custom rule adds an inspection finding. Built-in adapters implement the authority for each cleanup operation.

    {
      "schema": 1,
      "revision": "sample-1",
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

## Bring an agent

The embedded terminal uses Qtbar’s AppKit renderer, Rust VT core and native PTY host. Its loader prefers the version-1 terminal library inside an updated Qtbar.app in /Applications or alongside QtClean. At the next QtClean launch it uses that library and its matching host. On request the terminal can open a native cleanup review bound to the exact current selection. The owner confirms the resulting list before execution. A signed bundled build covers machines with an older or absent Qtbar installation.

Opening a project displays its local inventory. Submitting the first question starts the Codex TUI using the existing subscription login and Sol Medium. The agent receives the project brief and the bundled instructions from mac/Agent/project.md. Its scoped MCP server supplies cached links, other owners of shared resources, a live Docker check, folder metadata and current owner choices. The console stays attached while moving between projects with a conversation. A new scan gives the project a new context. Other MCP clients can use the same project-scoped interface.

The Rust scanner and generation classifier run locally without a model. **Найти ещё с Sol…** checks the project again and presents optional related items. **Очистить с Sol…** reviews the current selection. Each extra starts unchecked. After **Поручить Sol**, the agent calls exact operations from the confirmed list in bounded groups and receives completion records. QtClean rejects foreign IDs, respects owner holds and revalidates every resource before its native operation. Model failure leaves pending items in the queue. Docker additionally requires a fresh project-bound review, a final decision from the bundled Sol client and a live engine check. A plain object ticket cannot remove Docker resources.

Open a finding and press **Спросить Sol** to ask GPT‑6.2‑Sol about that folder, file or Docker object. The macOS client uses the installed Codex CLI and its ChatGPT login. A question sends the selected object's metadata, project relationships, relevant filenames and recent questions about that object. The inspector displays the answer in place and accepts follow-ups. Browsing and marking work offline.

For project backup directories, the inspector lists individual files and their types. It compares same-sized sibling archives of the same format by SHA-256 and identifies a retained copy by name. Select an eligible extra copy and press **В Корзину** to confirm. The engine checks both files again, including filesystem identity, Git tracking, open files and Docker mounts. SHA-256 establishes byte equivalence. Backup restorability needs a separate check.

Choose **Оставить**, **Проверить копию**, **Отложить** or **К удалению** to record your decision. **Мой разбор** brings marked items and conversations together across projects. Marks on individual files bind to their filesystem identity. A hold on a folder applies to its selectable children. Marking an item for removal records intent. Moving it requires a separate manual selection and confirmation.

External clients can copy a stdio configuration from **Параметры → Обмен данными**. The default connection provides opaque IDs, classifications, sizes and relationships. The separate named option includes project paths, branch names and local evidence.

The server reads the last completed scan. Its tools list projects, page through a project's resources and sessions, inspect a resource or session, and browse unassigned objects. A connected agent can call `propose_review` with the scan ID and advisory notes. Each note can suggest a project and session with a reason. Open **Предложения агента** to review them before accepting. The session and project IDs must exist in the same scan. Accepted suggestions appear alongside measured relationships and carry an agent label. The MCP server exposes no removal tools.

For a file-based review, export a brief and import the returned notes. The review skill describes both workflows. [QtClean review skill](skills/qtclean-review/SKILL.md)

The app stores its report, annotations, finding conversations, owner marks and last move receipt in the user's Application Support/QtClean directory. A team-signed build can supply a shared App Group for the optional aggregate count and timestamp in the medium widget. The local widget reads volume capacity using its own sandbox. The repository contains synthetic test fixtures.

## Development

Forks can choose their own bundle IDs. For a provisioned App Group, set QtCleanGroup in both Info.plist files and the matching com.apple.security.application-groups entitlement in both targets. The library can be used with default-features disabled to omit the CLI dependency.

The Rust library owns the catalog, discovery, measurements, Git and Docker evidence, and preview validation. The CLI exposes those operations to SwiftUI over a one-shot JSON command. The native client owns presentation, scope selection and file dialogs. WidgetKit reads its small summary independently of the engine. Platform-specific recycling sits at the action boundary.

Run the local checks:

    cargo fmt --all --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    deslop-please
    scripts/build-macos.sh
    scripts/check-native.sh

The structural check uses deslop-please 0.1.6 with the pinned rust-analyzer component. The native contracts exercise wire decoding, annotation boundaries and off-screen rendering. The macOS recycling test moves a disposable fixture into Finder's Trash, verifies the returned path and restores it inside the fixture.

Run `QTCLEAN_TEST_PROJECT_SOL=1 scripts/check-native.sh` to exercise a real Codex turn inside the off-screen Qtbar PTY with a disposable project and a synthetic selected file.

For an opt-in operator integration check, build the release app and run `QTCLEAN_TEST_SOL_OPERATOR=1 scripts/check-native.sh`. It uses the existing Codex login to review and execute an operation on a disposable webpack fixture, verifies the Finder receipt and restores the file.

GitHub Actions includes Linux and macOS jobs for future pushes. The license is MIT.

Git metadata follows the porcelain format and status flags documented by Git. [Worktrees](https://git-scm.com/docs/git-worktree) · [Status](https://git-scm.com/docs/git-status)

Docker estimates come from the local daemon. [Disk usage](https://docs.docker.com/reference/cli/docker/system/df/) · [Exact Buildx filters](https://docs.docker.com/reference/cli/docker/buildx/prune/) · [Docker Desktop disk image](https://docs.docker.com/desktop/troubleshoot-and-support/faqs/macfaqs/)

The Cargo adapter recognizes a specific compiler cache layout. [Cargo build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html)

The macOS widget uses a native extension target. [WidgetKit](https://developer.apple.com/documentation/widgetkit/creating-a-widget-extension)
