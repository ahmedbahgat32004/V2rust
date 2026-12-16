#!/usr/bin/env bash
# Runs the subscription rules on the host. The module is plain Rust over base64 and JSON,
# with no Android or egui dependency, so it is compiled here on its own instead of through
# the Android target the app itself needs.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/src"
cp "$root/phase2/src/subscription.rs" "$work/src/"
printf 'pub mod subscription;\n' > "$work/src/lib.rs"
cat > "$work/Cargo.toml" <<'EOF'
[package]
name = "v2rust-subscription-tests"
version = "0.1.0"
edition = "2021"

[lib]
path = "src/lib.rs"

[dependencies]
base64 = "0.22"
serde_json = "1"
EOF
cd "$work"
cargo test --quiet
