#!/usr/bin/env bash
# The versionCode mapping, checked on its own so a release can never be numbered by hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
checks=0
expect() {
  local input=$1 want_code=$2 want_name=$3 got
  got=$(bash "$root/ci/version.sh" "$input")
  [[ $got == "$want_code $want_name" ]] || {
    echo "FAIL $input: expected '$want_code $want_name', got '$got'" >&2
    exit 1
  }
  checks=$(( checks + 1 ))
}
expect 0.1.0 1 0.1.0
expect 0.1.1 101 0.1.1
expect 1.0.0 10000 1.0.0
expect 1.2.3 10203 1.2.3
expect android-v0.1.1 101 0.1.1
expect v0.1.0-release-ci4 1 0.1.0
expect android-v0.2.0 200 0.2.0

# A tag with no version in it, and a version that would collide, must both be refused.
for bad in android-latest 0.100.0 0.1.100; do
  if bash "$root/ci/version.sh" "$bad" > /dev/null 2>&1; then
    echo "FAIL $bad: expected a refusal" >&2
    exit 1
  fi
  checks=$(( checks + 1 ))
done
echo "PASS: $checks version cases"
