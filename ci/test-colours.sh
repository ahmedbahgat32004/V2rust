#!/usr/bin/env bash
# Fails when the UI writes a colour of its own instead of taking one from the palette.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
python3 "$root/ci/test-colours.py"
