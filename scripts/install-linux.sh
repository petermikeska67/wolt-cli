#!/usr/bin/env bash
set -euo pipefail

# Build and install woltctl on Linux using pure-Rust dependencies (no pkg-config or libdbus-1-dev needed).
cargo build --release
cargo install --path . --locked
echo "Installed woltctl to $(command -v woltctl || echo ~/.cargo/bin/woltctl)"
