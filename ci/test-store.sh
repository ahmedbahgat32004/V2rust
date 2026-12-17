#!/usr/bin/env bash
# Runs the durable store's own rules on the host: what a store written by an older build
# must still load, what a subscription has to keep across a save and a load, and that a
# blob that is not a store is refused instead of guessed at. The module is plain Rust over
# serde and JSON, so it compiles here on its own instead of through the Android target.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/src"
cp "$root/phase2/src/store.rs" "$work/src/"
printf 'pub mod store;\n' > "$work/src/lib.rs"
cat > "$work/Cargo.toml" <<'EOF'
[package]
name = "v2rust-store-tests"
version = "0.1.0"
edition = "2021"

[lib]
path = "src/lib.rs"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
EOF
cd "$work"
cargo test --quiet
