#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$ROOT"
CARGO_TARGET_DIR="$ROOT/target"
export CARGO_TARGET_DIR
cargo build --workspace --release --locked
mkdir -p "$ROOT/build"
install -m 755 "$CARGO_TARGET_DIR/release/freeloid" "$ROOT/build/freeloid"
