#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
xcrun swiftc -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macosx14.0" \
  mac/Shared/*.swift mac/App/{AgentReview,Engine,Inspector,Inventory,Models,Store}.swift \
  mac/Tests/NativeContracts.swift -o build/native-contracts
build/native-contracts build/inspector.png "$@"
