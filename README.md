# QtClean

QtClean helps developers understand what their tools leave on disk. Start a scan, inspect the evidence behind a finding, and preview the exact objects eligible for the macOS Trash. The native app includes a menu bar entry and a small or medium WidgetKit widget. The first interface is in Russian.

## Run on macOS

The app targets macOS 14 or later. Building requires Rust via rustup and Apple Command Line Tools with a macOS 14+ SDK and Swift 6. The build uses the development toolchain pinned in this repository.

    scripts/build-macos.sh
    open build/QtClean.app

For daily use, place the bundle in your Applications folder and open it. Open **Проверить → Полная проверка** to inspect projects, caches and local Docker. **Параметры** selects project roots and additional rules. **С планом** shows findings with a cleanup adapter. A separate age selector and preview show the objects in each batch. Finder can reveal the latest moved items through **Параметры**. Emptying the Trash is a separate Finder operation.

Add **Диск и проверка QtClean** in the macOS widget gallery. The widget measures free space on its own volume. A manual scan requests a timeline refresh. Clicking the widget opens the saved report. The bundle uses a local ad-hoc signature for development. Distribution signing, a team-owned App Group, provisioning and notarization belong to a public release.

## Coverage

| Source | Evidence | Available action |
| --- | --- | --- |
| Cargo | Manifest, cache signature, ignored target, tracked-file check, compiler files and session locks | Preview and recycle older completed incremental sessions. Keep the newest session per compilation unit. |
| npm | Fixed SHA-512 cache layout, age, content digest and filesystem identity | Preview and recycle verified objects. Packages may need downloading again. |
| Git worktrees | Porcelain registration, lock, detached HEAD, active files, index flags, ignored and untracked files, submodules, in-progress operations, ancestry in the primary checkout | Inspect, reveal in Finder and annotate. |
| Docker | Local context, daemon counts and reclaimable estimates, references from running and stopped containers, untagged images and their unique layers | Inspect. Volumes, containers and the VM disk are protected. |
| Shared stores and project build output | Signatures for SwiftPM, Next.js, Node, Go, uv, pnpm, Homebrew, browser binaries and other developer tools | Inspect and reveal. |
| Project and agent leftovers | Runtime staging, preview workspaces, audit packages, hidden project data, backup and recovery directories, agent histories | Inspect sizes and provenance. Preserved data carries a separate status. |

Per-row sizes on Unix are allocated blocks with hard links deduplicated inside the row. Parent folders, worktrees, shared layers and the Docker VM can overlap. The app displays individual measurements. APFS clones, snapshots and retained Trash can affect the eventual free space. A partial measurement shows a lower bound.

The default project roots are available directories among ~/Work, ~/.codex/worktrees, ~/.claude/worktrees and ~/.cursor/worktrees. A selected root replaces those defaults. The scanner bounds discovery to eight levels and 120,000 directories, skips dependency and data trees, and reports limited coverage. Folder measurements stay on one filesystem and share traversal across nested findings. Git checks use local history. Remote branch state and the owner's plans require separate evidence.

## Command line

    cargo run --locked --release -- scan --quick
    cargo run --locked --release -- scan --root /path/to/projects
    cargo run --locked --release -- scan --root /path/to/projects --workspace-only
    cargo run --locked --release -- plan --kind cargo --path /path/to/project/target --days 7

The commands print versioned JSON. A preview holds up to 24 eligible entries ordered by size. The apply command accepts the same kind, path and age together with the preview token in --confirm. It rebuilds the plan, checks open files, locks Cargo profiles and sessions, rechecks object identity, and moves each object with Foundation. The receipt identifies its original and Trash locations. A partial move reports completed objects and the first error. Replaying an obsolete preview requires a fresh review.

The portable Rust crate provides discovery and classification. The macOS adapter handles the Trash. Git and lsof provide local evidence. Missing process evidence protects a worktree. Docker uses its CLI and, for image details, the Engine API over the local Unix socket. A missing Docker daemon leaves the filesystem inventory available.

## Extend the rules

The bundled signatures live in rules/catalog.json. An additional local JSON catalog can be selected in the app or passed with --rules. Each rule names an anchor, a relative path, a category, a verdict and an explanation. The final path component can end with an asterisk. A project rule can require a sibling manifest via marker. A custom rule adds an inspection finding. The two built-in cleanup adapters implement the authority to move files.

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

Export a brief through **Агент**. The default form includes finding IDs, categories, byte counts and Git evidence. An explicit second option includes branch names. Absolute paths, file contents and prior notes stay in the local report. Give the brief and the qtclean-review skill to a local model or an agent of your choice. Import its resulting JSON to display notes in the inspector. Notes are bound to the scan and do not grant cleanup permissions.

The app stores its report, annotations and last move receipt in the user's Application Support/QtClean directory. A team-signed build can supply a shared App Group for the optional aggregate count and timestamp in the medium widget. The local widget reads volume capacity using its own sandbox. The repository contains synthetic test fixtures.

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

GitHub Actions includes Linux and macOS jobs for future pushes. The license is MIT.

Git metadata follows the porcelain format and status flags documented by Git. [Worktrees](https://git-scm.com/docs/git-worktree) · [Status](https://git-scm.com/docs/git-status)

Docker estimates come from the local daemon. [Disk usage](https://docs.docker.com/reference/cli/docker/system/df/) · [Docker Desktop disk image](https://docs.docker.com/desktop/troubleshoot-and-support/faqs/macfaqs/)

The Cargo adapter recognizes a specific compiler cache layout. [Cargo build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html)

The macOS widget uses a native extension target. [WidgetKit](https://developer.apple.com/documentation/widgetkit/creating-a-widget-extension)
