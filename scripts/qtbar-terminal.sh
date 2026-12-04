# Sourced from the QtClean repository root by the macOS build and native contracts.
# Use the same checkout for the PTY host, C ABI, renderer and keyboard mapping.
qtbar_root=${QTBAR_SOURCE_ROOT:-}
if [[ -z "$qtbar_root" ]]; then
  for candidate in ../qtbar ../../qtbar; do
    if [[ -f "$candidate/qtbar-terminal/Package.swift" ]]; then qtbar_root="$candidate"; break; fi
  done
fi
if [[ ! -f "$qtbar_root/qtbar-terminal/Package.swift" ]]; then
  echo 'Set QTBAR_SOURCE_ROOT to the Qtbar checkout that contains qtbar-terminal.' >&2
  exit 1
fi
qtbar_root=$(cd "$qtbar_root" && pwd)
qtbar_rust="$qtbar_root/portbar-src"
(cd "$qtbar_rust" && cargo build --locked --release -p qtbar-term && cargo build --locked --release --bin qtbar-terminal-host)
qtbar_products="$(cd "$qtbar_rust" && cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release"
kit="$PWD/build/terminal-kit"
"$qtbar_root/qtbar-terminal/scripts/build-embed.sh" "$kit" "$qtbar_products"
qtbar_frameworks="Qtbar.app/Contents/Helpers/Qtbar Terminal.app/Contents/Frameworks"
terminal_flags=(-I "$kit" -I "$kit/QtbarTermC" -L "$kit" -lQtbarTerminalKit.1
  -Xlinker -rpath -Xlinker "/Applications/$qtbar_frameworks"
  -Xlinker -rpath -Xlinker "@executable_path/../../../$qtbar_frameworks"
  -Xlinker -rpath -Xlinker "@executable_path/../Frameworks")
