#!/usr/bin/env bash
# One core, one version, one place - checked, not asserted.
#
# The APK shipped sing-box 1.14.8 while the Windows package shipped 1.14.9, because the
# Android pin was a second copy of a number that lived in two files. core/VERSION is now
# the only place a core version is written, and this script fails when the Windows branch
# and the Android branch disagree about it.
#
#   ci/check-core-parity.sh [WINDOWS_REF]        (default: origin/windows-1.99)
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
where=${1:-origin/windows-1.99}
mine=$(grep -E '^version=' "$root/core/VERSION" | cut -d= -f2-)
: "${mine:?core/VERSION has no version}"
if [[ -f $where ]]; then
  # a file that names the version, so the check can be driven by a test
  win=$(grep -oE '[0-9]+\.[0-9]+\.[0-9]+' "$where" | head -1)
else
  src=$(git -C "$root" show "$where:core/build-core.sh" 2>/dev/null) || {
    echo "FAIL: $where has no core/build-core.sh to compare against" >&2
    exit 2
  }
  win=$(printf '%s\n' "$src" | grep -oE '^VERSION=v[0-9]+\.[0-9]+\.[0-9]+' | head -1 | cut -d= -f2- | sed 's/^v//')
fi
: "${win:?$where names no core version}"
if [[ $mine != "$win" ]]; then
  echo "FAIL: the APK ships core $mine, the Windows package ships $win" >&2
  exit 1
fi
echo "core parity: both platforms ship $mine"
