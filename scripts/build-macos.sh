#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
app="$PWD/build/QtClean.app/Contents"
widget="$app/PlugIns/QtCleanWidget.appex/Contents"
mkdir -p "$app/MacOS" "$app/Resources" "$widget/MacOS"
cargo build --locked --release
cp target/release/qtclean "$app/MacOS/qtclean-engine"
cp mac/App/Info.plist "$app/Info.plist"
cp mac/Widget/Info.plist "$widget/Info.plist"
target="$(uname -m)-apple-macosx14.0"
compile() { xcrun swiftc -O -swift-version 5 -parse-as-library -target "$target" "$@"; }
compile mac/Shared/*.swift mac/App/*.swift -o "$app/MacOS/QtClean"
compile -application-extension mac/Shared/*.swift mac/Widget/*.swift -o "$widget/MacOS/QtCleanWidget"
swift scripts/icon.swift "$PWD/build/QtClean.iconset"
iconutil -c icns build/QtClean.iconset -o "$app/Resources/QtClean.icns"
codesign --force --sign - --identifier dev.qtclean.engine "$app/MacOS/qtclean-engine"
codesign --force --sign - --entitlements mac/Widget/QtCleanWidget.entitlements "$app/PlugIns/QtCleanWidget.appex"
codesign --force --sign - --entitlements mac/App/QtClean.entitlements "$PWD/build/QtClean.app"
codesign --verify --deep --strict "$PWD/build/QtClean.app"
