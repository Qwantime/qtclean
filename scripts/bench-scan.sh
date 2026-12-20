#!/bin/bash
# Time `qtclean scan` with the given arguments: scripts/bench-scan.sh --no-docker
# RUNS sets the number of runs (default 5); BIN benchmarks another binary.
set -euo pipefail
cd "$(dirname "$0")/.."
export LC_ALL=C
runs=${RUNS:-5}
bin=${BIN:-target/release/qtclean}
[[ -n "${BIN:-}" ]] || cargo build --locked --release --quiet
TIMEFORMAT='%R %U %S'
walls=()
for ((i = 1; i <= runs; i++)); do
  timing=$({ time "$bin" scan "$@" >/dev/null 2>&1; } 2>&1) || {
    echo "run $i: scan failed" >&2
    exit 1
  }
  read -r wall user sys <<<"$timing"
  echo "run $i: $wall s (user $user s, sys $sys s)"
  walls+=("$wall")
done
sorted=($(printf '%s\n' "${walls[@]}" | sort -n))
echo "min ${sorted[0]} s, median ${sorted[$(((runs - 1) / 2))]} s"
