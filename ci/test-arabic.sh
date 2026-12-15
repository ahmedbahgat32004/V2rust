#!/usr/bin/env bash
# Runs the Arabic shaping tests on the host. The shaper is plain Rust with no
# Android dependencies, so it is compiled here on its own instead of through the
# Android target the app itself needs.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/src"
cp "$root/phase2/src/arabic.rs" "$root/phase2/src/arabic_table.rs" "$work/src/"
printf 'pub mod arabic;\npub mod arabic_table;\n' > "$work/src/lib.rs"
cat > "$work/Cargo.toml" <<'EOF'
[package]
name = "v2rust-arabic-tests"
version = "0.1.0"
edition = "2021"

[lib]
path = "src/lib.rs"
EOF
cd "$work"
cargo test --quiet
