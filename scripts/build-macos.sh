#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
app="$PWD/build/QtClean.app/Contents"
widget="$app/PlugIns/QtCleanWidget.appex/Contents"
mkdir -p "$app/MacOS" "$app/Resources" "$widget/MacOS"
source scripts/qtbar-terminal.sh
cargo build --locked --release
cp target/release/qtclean "$app/MacOS/qtclean-engine"
mkdir -p "$app/Frameworks"
cp "$kit/libQtbarTerminalKit.1.dylib" "$app/Frameworks/"
cp "$qtbar_products/qtbar-terminal-host" "$app/MacOS/qtbar-terminal-host"
cp mac/Agent/project.md "$app/Resources/project-agent.md" && rm -rf "$app/Resources/playbooks" && cp -R mac/Agent/playbooks mac/Agent/triage.md mac/Agent/triage.schema.json "$app/Resources/"
cp mac/App/Info.plist "$app/Info.plist"
cp mac/Widget/Info.plist "$widget/Info.plist"
target="$(uname -m)-apple-macosx14.0"
compile() { xcrun swiftc -O -swift-version 5 -parse-as-library -target "$target" "$@"; }
compile "${terminal_flags[@]}" -Xlinker -rpath -Xlinker "@executable_path/../Frameworks" \
  mac/Shared/*.swift mac/App/*.swift -o "$app/MacOS/QtClean"
compile -application-extension mac/Shared/*.swift mac/Widget/*.swift -o "$widget/MacOS/QtCleanWidget"
swift scripts/icon.swift "$PWD/build/QtClean.iconset"
iconutil -c icns build/QtClean.iconset -o "$app/Resources/QtClean.icns"
source scripts/signing.sh
sign() {
  local said
  said=$(codesign --force --sign "$sign_identity" "$@" 2>&1) || { echo "$said" >&2; return 1; }
}
sign "$app/Frameworks/libQtbarTerminalKit.1.dylib"
sign --identifier dev.qtclean.terminal-host "$app/MacOS/qtbar-terminal-host"
sign --identifier dev.qtclean.engine "$app/MacOS/qtclean-engine"
sign --entitlements mac/Widget/QtCleanWidget.entitlements "$app/PlugIns/QtCleanWidget.appex"
sign --entitlements mac/App/QtClean.entitlements "$PWD/build/QtClean.app"
codesign --verify --deep --strict "$PWD/build/QtClean.app"
