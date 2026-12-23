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
# The Go line in core/VERSION is part of the core, not a detail: a different toolchain is
# a different libbox.so, and a workflow that pins a different Go ships a BUILD.txt that
# names a toolchain it was not built with. That was true of both workflows until now.
go_mine=$(grep -E '^go=' "$root/core/VERSION" | cut -d= -f2- | sed 's/^go//')
: "${go_mine:?core/VERSION has no go version}"
for wf in .github/workflows/android.yml .github/workflows/release.yml; do
  go_wf=$(grep -oE "go-version: '[0-9]+\.[0-9]+\.[0-9]+'" "$root/$wf" | head -1 | tr -dc '0-9.')
  : "${go_wf:?$wf pins no Go version}"
  if [[ $go_mine != "$go_wf" ]]; then
    echo "FAIL: $wf builds with Go $go_wf, core/VERSION says Go $go_mine" >&2
    exit 1
  fi
done
echo "core parity: both platforms ship $mine, built with Go $go_mine"
