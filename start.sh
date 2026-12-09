#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# Cross-platform launcher for macOS and Linux using the Rust server.
if command -v cargo >/dev/null 2>&1; then
  cargo run --release -p mcvt-server
elif [ -x "./target/release/mcvt-server" ]; then
  ./target/release/mcvt-server
else
  echo "Error: cargo not found and ./target/release/mcvt-server not built." >&2
  exit 1
fi
