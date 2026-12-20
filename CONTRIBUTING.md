# Working on QtClean

## What you need

- macOS 14 or later, Apple Command Line Tools with Swift 6.2 or newer.
- Rust through rustup. The toolchain version is pinned in `rust-toolchain.toml`.
- A checkout of Qtbar next to this repository, or `QTBAR_SOURCE_ROOT` pointing at one. The
  embedded project terminal is built from it. Qtbar is a private repository: without it the
  app does not build, and the engine builds, tests and runs on its own.
- Optional: `restic` for the archive (`brew install restic`), Docker Desktop for the Docker
  checks (without it those tests pass without running), the Claude Code CLI for the agent,
  QtArchitect for records (a separate tool of the same author, not public: without it the
  records page says the program was not found).

The engine alone builds and tests on Linux: `cargo test --locked`. CI runs exactly that, on
Linux and on macOS. The app is checked on the developer's Mac with the two scripts below.

## Checks before a commit

    cargo fmt --all --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    deslop-please
    scripts/build-macos.sh
    scripts/check-native.sh

`deslop-please` is a structural linter for Rust (module cycles, leaked fields, shallow
modules, wide directories, long files). Fix what it reports instead of adding an allow list.

`scripts/check-native.sh` compiles the app sources with the contracts under `mac/Tests` and
runs them. They render the screens off screen to PNG files under `build/`, drive the real
engine, and move disposable fixtures to the Finder Trash and back. No window appears. Checks
that call a real agent are opt-in through the environment variables named in the test
sources.

## Rules of the house

- The engine proves, the owner decides. A new operation that removes anything goes through
  the engine's checks, produces a receipt, and is recoverable, or it says plainly that it is
  not. Nothing in the app or the agent may bypass those checks.
- Tests never touch the owner's real data. A fixture lives in a temporary folder, or, when
  the engine must see it under the home folder, in `~/Library/Caches/dev.qtclean.bench`.
- The engine is the boundary: the app calls one command and reads one JSON answer. Keep it
  usable from a terminal.
- Interface text is Russian. Code, comments, commit messages and these documents are
  English. Text written for the agent (its guide and the project brief) is English, because
  the same facts cost about half the tokens.
- A commit message says what changed for the owner and why, in sentences.

## Signing

`scripts/build-macos.sh` signs with a self-signed certificate that `scripts/signing.sh`
creates once in its own keychain (`~/Library/Keychains/qtclean-signing.keychain-db`). macOS
binds privacy grants such as Full Disk Access to the signature, so a stable identity keeps
them between builds. Set `QTCLEAN_SIGN_IDENTITY` to use your own identity, or to `-` for an
ad hoc signature. A build for distribution needs a Developer ID, an App Group for the widget
and notarization.

## Measuring

- `scripts/bench-scan.sh` times the inventory.
- `bench/agent.py` compares the QtClean agent with plain Claude Code on a disposable project
  and writes the results under `bench/results/`. It spends tokens on your Claude subscription.

Numbers in the README come from these two. Change them only together with the result files.
