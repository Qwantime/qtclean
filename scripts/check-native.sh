#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
sources=()
for source in mac/App/*.swift; do
  [[ "$source" == mac/App/QtCleanApp.swift ]] || sources+=("$source")
done
xcrun swiftc -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macosx14.0" \
  mac/Shared/*.swift "${sources[@]}" \
  mac/Tests/NativeContracts.swift -o build/native-contracts
build/native-contracts build/inspector.png "$@"
