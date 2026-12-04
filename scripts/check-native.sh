#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
export MACOSX_DEPLOYMENT_TARGET=14.0
source scripts/qtbar-terminal.sh
sources=()
for source in mac/App/*.swift; do
  [[ "$source" == mac/App/QtCleanApp.swift ]] || sources+=("$source")
done
xcrun swiftc -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macosx14.0" \
  "${terminal_flags[@]}" -Xlinker -rpath -Xlinker "@executable_path/terminal-kit" mac/Shared/*.swift "${sources[@]}" \
  mac/Tests/*.swift -o build/native-contracts
build/native-contracts build/inspector.png "$@"
