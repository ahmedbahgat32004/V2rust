#!/bin/sh
# The gates a release has to pass, run before a tag is asked for.
#
# A version number is spent only by a published asset, so nothing here creates
# anything: no tag, no release, no asset. It runs the checks a runner would run
# and says plainly which of them it cannot run here.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# the mingw the Windows target needs, when it is installed where the local
# build keeps it. Discovered rather than written down: a path with a version in
# it is a path that goes stale.
for d in /tmp/mingw/*/bin; do
    [ -d "$d" ] && PATH="$d:$PATH"
done
export PATH="$HOME/.cargo/bin:$PATH"

echo "== library tests"
cargo test --lib

echo "== integration suites"
cargo test --tests

echo "== the pages, drawn offscreen"
# `cargo test --tests` skips a target whose feature is off, so the page tests ran
# only in CI and a broken one cost a run. They are named here for the same
# reason ci.yml names them.
cargo test --test sub_fetch
cargo test --test core_death
cargo test --features pages --test log_page --test settings_rows --test colour_preview --test colours_page --test home_rows --test settings_page

echo "== the window code compiles for Windows"
cargo check --target x86_64-pc-windows-gnu --features gui --bins --tests

echo "== clippy, against the baseline in ci.yml"
base=$(grep -o 'baseline [0-9]*' .github/workflows/ci.yml | head -1 | cut -d' ' -f2)
have=$(cargo clippy --target x86_64-pc-windows-gnu --features gui --bins --tests 2>&1 \
    | grep -E '^warning: ' | grep -v generated | wc -l | tr -d ' ')
echo "clippy findings: $have (baseline $base)"
if [ "$have" -gt "$base" ]; then
    echo "clippy grew past the baseline: a new finding is a cut that does not ship" >&2
    exit 1
fi

echo "== what this does not run, and the runner does"
echo "   the self-test against the real core, the packaging job, and the zip's own digest."
echo "   Those run in CI on every push, and the release workflow runs them again before it tags."
echo "release-dry: ok"
