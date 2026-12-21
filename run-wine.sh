#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXE_SRC="$SCRIPT_DIR/target/x86_64-pc-windows-gnu/release/feather.exe"
RUN_DIR="$SCRIPT_DIR/target/wine-test"

if [[ "${1:-}" == "--build" || ! -f "$EXE_SRC" ]]; then
  echo "Building Windows release binary (x86_64-pc-windows-gnu)..."
  cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --release --target x86_64-pc-windows-gnu
fi

# Stage in an isolated portable directory so Wine tests stay separate from Linux data
mkdir -p "$RUN_DIR/feather-data"
cp -f "$EXE_SRC" "$RUN_DIR/feather.exe"

echo "Launching Feather (Windows build) in Wine..."
echo "  Binary:   $RUN_DIR/feather.exe"
echo "  Data dir: $RUN_DIR/feather-data"
exec wine "$RUN_DIR/feather.exe"
