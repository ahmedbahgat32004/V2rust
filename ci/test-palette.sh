#!/usr/bin/env bash
# Runs the palette tests on the host: the keys, the two themes, the saved overrides.
# The module has no Android or egui dependency, so it is compiled on its own.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/src"
cp "$root/phase2/src/palette.rs" "$work/src/"
printf 'pub mod palette;\n' > "$work/src/lib.rs"
cat > "$work/Cargo.toml" <<'EOF'
[package]
name = "v2rust-palette-tests"
version = "0.1.0"
edition = "2021"

[lib]
path = "src/lib.rs"
EOF
cd "$work"
cargo test --quiet
